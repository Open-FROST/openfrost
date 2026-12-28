//! This module implements the typed Bitcoin Core JSON-RPC client.

use std::fmt;
use std::io::ErrorKind;
use std::path::PathBuf;

use ofw_http::HttpError;
use ofw_json::{Number, Value};

use crate::parse::{parse_chain_info, parse_wallet_names, verify_watch_only_wallet_info};
use crate::rpc::{encode_wallet_path, send_rpc_once, validate_host, RpcFrame, RpcLimits};
use crate::transport::Connector;
use crate::{AuthSource, BlockHash, ChainInfo, ChainNetwork, CoreRpcError, RpcAuth};

/// Bitcoin Core returns RPC error -18 when a requested wallet does not exist on disk.
const RPC_WALLET_NOT_FOUND: i64 = -18;

/// Bitcoin Core returns RPC error -35 when a wallet is already loaded.
const RPC_WALLET_ALREADY_LOADED: i64 = -35;

/// This talks to a Bitcoin Core node over JSON-RPC using a caller-supplied [`Connector`].
///
/// Its [`fmt::Debug`] shows only the target host and omits all credentials and cookie paths.
pub struct CoreRpcClient<C> {
    connector: C,
    host: String,
    active_auth: Option<RpcAuth>,
    cookie_path: Option<PathBuf>,
    limits: RpcLimits,
    next_id: u64,
}

impl<C> fmt::Debug for CoreRpcClient<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreRpcClient")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl<C: Connector> CoreRpcClient<C> {
    /// `new` creates a Bitcoin Core client for `host` with the given authentication source and
    /// limits. Each field caps all methods. Use [`RpcLimits::DEFAULT`] for the method defaults.
    ///
    /// # Errors
    ///
    /// Invalid `Host` header values return [`CoreRpcError::InvalidTarget`].
    pub fn new(
        connector: C,
        host: impl Into<String>,
        auth: AuthSource,
        limits: RpcLimits,
    ) -> Result<Self, CoreRpcError> {
        let host = host.into();
        validate_host(&host)?;
        let (active_auth, cookie_path) = match auth {
            AuthSource::Static(creds) => (Some(creds), None),
            AuthSource::CookieFile(path) => (None, Some(path)),
        };
        Ok(Self {
            connector,
            host,
            active_auth,
            cookie_path,
            limits,
            next_id: 1,
        })
    }

    /// `get_blockchain_info` fetches chain status and enforces that the node runs `expected_net`.
    ///
    /// # Errors
    ///
    /// A network mismatch returns [`CoreRpcError::WrongNetwork`]. Transport, auth, JSON, and
    /// protocol errors return their corresponding [`CoreRpcError`] variants.
    pub fn get_blockchain_info(
        &mut self,
        expected_net: ChainNetwork,
    ) -> Result<ChainInfo, CoreRpcError> {
        let limits = self.limits.cap(RpcLimits::SMALL);
        let value = self.call("/", "getblockchaininfo", Vec::new(), limits)?;
        parse_chain_info(&value, expected_net)
    }

    /// `get_block_hash` returns the block hash at `height` in Bitcoin internal wire byte order.
    ///
    /// # Errors
    ///
    /// Heights above Bitcoin Core's signed 32-bit integer range return
    /// [`CoreRpcError::InvalidTarget`]. Non-string or bad hex values return
    /// [`CoreRpcError::InvalidResponse`]. Transport, JSON, ID, and RPC errors return their
    /// matching [`CoreRpcError`] variants.
    pub fn get_block_hash(&mut self, height: u64) -> Result<BlockHash, CoreRpcError> {
        if height > i32::MAX as u64 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let params = vec![Value::Number(Number::from(height))];
        let limits = self.limits.cap(RpcLimits::SMALL);
        let value = self.call("/", "getblockhash", params, limits)?;
        let Value::String(hex_str) = value else {
            return Err(CoreRpcError::InvalidResponse);
        };
        BlockHash::from_hex(&hex_str)
    }

    /// `ensure_watch_wallet` loads or creates `wallet` and verifies it is a watch-only descriptor
    /// wallet.
    ///
    /// # Errors
    ///
    /// Invalid wallet names return [`CoreRpcError::InvalidTarget`]. Any wallet with private keys
    /// enabled or without descriptor support returns
    /// [`CoreRpcError::NotWatchOnlyDescriptorWallet`].
    pub fn ensure_watch_wallet(&mut self, wallet: &str) -> Result<(), CoreRpcError> {
        let wallet_path = encode_wallet_path(wallet)?;
        let small = self.limits.cap(RpcLimits::SMALL);
        let loaded = parse_wallet_names(&self.call("/", "listwallets", Vec::new(), small)?)?;
        if !loaded.iter().any(|name| name == wallet) {
            self.load_or_create_watch_wallet(wallet, small)?;
        }
        let info = self.call(&wallet_path, "getwalletinfo", Vec::new(), small)?;
        verify_watch_only_wallet_info(&info)
    }

    /// This tries `loadwallet` first and falls back to watch-only `createwallet` on RPC error -18.
    fn load_or_create_watch_wallet(
        &mut self,
        wallet: &str,
        limits: RpcLimits,
    ) -> Result<(), CoreRpcError> {
        let params = vec![Value::String(wallet.into())];
        match self.call("/", "loadwallet", params, limits) {
            Ok(_)
            | Err(CoreRpcError::Rpc {
                code: RPC_WALLET_ALREADY_LOADED,
                ..
            }) => Ok(()),
            Err(CoreRpcError::Rpc {
                code: RPC_WALLET_NOT_FOUND,
                ..
            }) => {
                let _ = self.call("/", "createwallet", watch_wallet_params(wallet), limits)?;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Ordinary calls retain their smaller budget even with the default client ceiling.
    pub(crate) fn limits(&self) -> RpcLimits {
        self.limits.cap(RpcLimits::STANDARD)
    }

    pub(crate) fn history_limits(&self) -> RpcLimits {
        self.limits.cap(RpcLimits::HISTORY)
    }

    /// This runs one JSON-RPC call and reloads a `.cookie` file at most once on HTTP 401.
    pub(crate) fn call(
        &mut self,
        path: &str,
        method: &str,
        params: Vec<Value>,
        limits: RpcLimits,
    ) -> Result<Value, CoreRpcError> {
        let method_json = Value::String(method.into()).to_string();
        let params_json = Value::Array(params).to_string();
        self.ensure_auth_loaded()?;
        match self.dispatch(path, &method_json, &params_json, limits) {
            Err(CoreRpcError::Unauthorized) if self.cookie_path.is_some() => {
                self.reload_cookie()?;
                let retry = self.dispatch(path, &method_json, &params_json, limits);
                if retry.as_ref().is_err_and(should_evict_cookie_after_retry) {
                    self.wipe_cached_auth();
                }
                retry
            }
            Err(error) if self.cookie_path.is_some() && is_early_reset(&error) => {
                self.wipe_cached_auth();
                Err(error)
            }
            outcome => outcome,
        }
    }

    /// This allocates the next JSON-RPC request id and performs one HTTP exchange.
    fn dispatch(
        &mut self,
        path: &str,
        method_json: &str,
        params_json: &str,
        limits: RpcLimits,
    ) -> Result<Value, CoreRpcError> {
        let id = self.take_id()?;
        let body = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":{method_json},\"params\":{params_json}}}"
        )
        .into_bytes();
        let auth = self
            .active_auth
            .as_ref()
            .ok_or(CoreRpcError::InvalidCookie)?;
        let frame = RpcFrame {
            host: &self.host,
            path,
            id,
            body,
            limits,
        };
        send_rpc_once(&mut self.connector, auth, frame)
    }

    /// This allocates a strictly increasing request id without wrapping.
    fn take_id(&mut self) -> Result<u64, CoreRpcError> {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(CoreRpcError::InvalidResponse)?;
        Ok(id)
    }

    /// This loads the initial `.cookie` file on first use when `AuthSource::CookieFile` is active.
    fn ensure_auth_loaded(&mut self) -> Result<(), CoreRpcError> {
        if self.active_auth.is_none() {
            let path = self.cookie_path.as_ref().ok_or(CoreRpcError::InvalidAuth)?;
            self.active_auth = Some(RpcAuth::read_cookie_file(path)?);
        }
        Ok(())
    }

    /// This reloads `.cookie` on HTTP 401 and wipes any stale cached credentials.
    fn reload_cookie(&mut self) -> Result<(), CoreRpcError> {
        let path = self
            .cookie_path
            .as_ref()
            .ok_or(CoreRpcError::Unauthorized)?;
        if let Some(auth) = self.active_auth.as_mut() {
            if let Err(error) = auth.replace_from_cookie_file(path) {
                self.wipe_cached_auth();
                return Err(error);
            }
            return Ok(());
        }
        self.active_auth = Some(RpcAuth::read_cookie_file(path)?);
        Ok(())
    }

    /// This drops and wipes any cached credentials after a failed cookie reload.
    fn wipe_cached_auth(&mut self) {
        if let Some(old) = self.active_auth.take() {
            #[cfg(test)]
            let mut old = old;
            #[cfg(test)]
            old.watch_drop();
            drop(old);
        }
    }
}

/// This builds the 7 arguments for creating a blank watch-only descriptor wallet.
fn watch_wallet_params(wallet: &str) -> Vec<Value> {
    vec![
        Value::String(wallet.into()),
        Value::Bool(true),
        Value::Bool(true),
        Value::String(String::new()),
        Value::Bool(false),
        Value::Bool(true),
        Value::Bool(true),
    ]
}

/// This identifies connection resets that can hide an HTTP 401 on a large request write.
fn is_early_reset(error: &CoreRpcError) -> bool {
    matches!(
        error,
        CoreRpcError::Http(HttpError::Io(io_err))
            if matches!(io_err.kind(), ErrorKind::BrokenPipe | ErrorKind::ConnectionReset)
    )
}

/// This evicts freshly reloaded cookie credentials if the retry still fails auth or resets.
fn should_evict_cookie_after_retry(error: &CoreRpcError) -> bool {
    matches!(error, CoreRpcError::Unauthorized) || is_early_reset(error)
}
