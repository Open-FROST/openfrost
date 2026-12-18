use super::*;
use crate::event::Id;

variants!(
/// Legacy device kinds. Other hardware uses Frostsnap with a separate label.
DeviceKind {
    /// Hardware signer.
    0 => Frostsnap,
    /// A key held by the application.
    1 => AppKey,
});

record!(
/// A device offered by a keygen participant.
DeviceRegistration {
    /// Identifier of the hardware or app key.
    device_id: DeviceId,
    /// Name displayed in the lobby.
    name: String,
    /// Device category understood by older clients.
    kind: DeviceKind,
});
record!(
/// A private invitation to the keygen protocol channel.
SubchannelInvite {
    /// Recipient key in even-Y compressed form.
    recipient: DeviceId,
    /// Binary NIP-44 payload.
    ciphertext: Vec<u8>,
});
record!(
    /// The public image used to recognize a share.
    ShareImage {
        /// Positive share index.
        index: ShareIndex,
        /// Public point for the share.
        image: Point,
    },
    |s: &ShareImage| {
        small_index(&s.index)?;
        point(&s.image, true)
    }
);
record!(
/// The information a recovery participant supplies for one device.
SharePost {
    /// Identifier of the hardware or app key.
    device_id: DeviceId,
    /// Name displayed during recovery.
    device_name: String,
    /// Legacy device category.
    device_kind: DeviceKind,
    /// Public share to match.
    share_image: ShareImage,
    /// Whether this device must consolidate the restored share.
    needs_consolidation: bool,
});

record!(
    /// Advisory manufacturer and model from a hardware signer announcement.
    ThirdPartySigner {
        /// Printable ASCII manufacturer name, 1 to 32 bytes.
        manufacturer: String,
        /// Printable ASCII model name, 1 to 32 bytes.
        model: String,
    },
    |s: &ThirdPartySigner| require(s.valid())
);

const MAX_LABEL: usize = 32;
impl ThirdPartySigner {
    fn valid(&self) -> bool {
        [&self.manufacturer, &self.model].into_iter().all(|s| {
            (1..=MAX_LABEL).contains(&s.len())
                && !s.starts_with(' ')
                && !s.ends_with(' ')
                && s.bytes().all(|c| (b' '..=b'~').contains(&c))
        })
    }
}

type Labels = Vec<Option<ThirdPartySigner>>;

// These fields are advisory. A broken vector loses the extension and
// a readable vector with one bad label loses only that label.
fn field<'a>(r: &mut Reader<'a>) -> Result<&'a str> {
    let n = r.length()?;
    std::str::from_utf8(r.take(n)?).map_err(|_| Error::Message)
}

fn label(r: &mut Reader<'_>, kind: &DeviceKind) -> Result<Option<ThirdPartySigner>> {
    let manufacturer = field(r)?;
    let model = field(r)?;
    if !matches!(kind, DeviceKind::Frostsnap)
        || manufacturer.len() > MAX_LABEL
        || model.len() > MAX_LABEL
    {
        return Ok(None);
    }
    let value = ThirdPartySigner {
        manufacturer: manufacturer.into(),
        model: model.into(),
    };
    Ok(value.valid().then_some(value))
}

fn labels(r: &mut Reader<'_>, devices: &[DeviceRegistration]) -> Result<Labels> {
    let len = r.length()?;
    require(len == devices.len())?;
    r.elements::<Option<ThirdPartySigner>>(len)?;
    let mut labels = Vec::with_capacity(len);
    for device in devices {
        labels.push(if r.get::<bool>()? {
            label(r, &device.kind)?
        } else {
            None
        });
    }
    require(labels.iter().any(Option::is_some))?;
    Ok(labels)
}

fn write_labels(w: &mut Writer, devices: &[DeviceRegistration], signers: &Labels) -> Result<()> {
    if signers.is_empty() {
        return Ok(());
    }
    require(signers.len() == devices.len())?;
    for (device, signer) in devices.iter().zip(signers) {
        if signer.is_some() {
            require(matches!(device.kind, DeviceKind::Frostsnap))?;
        }
    }
    if signers.iter().any(Option::is_some) {
        w.extension(signers)?;
    }
    Ok(())
}

#[cfg_attr(test, derive(PartialEq))]
/// Keygen lobby commands carried by kind 9002.
pub enum KeygenLobbyMessage {
    /// Announce that the coordinator is present.
    Presence,
    /// Offer the devices available for keygen.
    Register {
        /// Devices in registration order.
        devices: Vec<DeviceRegistration>,
        /// Advisory labels in device order, or empty if absent.
        signers: Labels,
    },
    /// Select registrations through the event references and distribute invites.
    StartKeygen {
        /// Encrypted invites for selected coordinators.
        invites: Vec<SubchannelInvite>,
        /// Required share count.
        threshold: u16,
    },
    /// Withdraw from the lobby.
    Leave,
    /// A request by the host or leader to end the lobby.
    CancelLobby,
    /// Confirm the referenced keygen start.
    AckKeygen,
}

impl Wire for KeygenLobbyMessage {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        match r.get::<u32>()? {
            0 => Ok(Self::Presence),
            1 => {
                let devices: Vec<DeviceRegistration> = r.get()?;
                let signers = r.extension(|r| labels(r, &devices)).unwrap_or_default();
                Ok(Self::Register { devices, signers })
            }
            2 => Ok(Self::StartKeygen {
                invites: r.get()?,
                threshold: r.get()?,
            }),
            3 => Ok(Self::Leave),
            4 => Ok(Self::CancelLobby),
            5 => Ok(Self::AckKeygen),
            _ => Err(Error::Message),
        }
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Presence => w.put(&0u32),
            Self::Register { devices, signers } => {
                w.put(&1u32)?;
                w.put(devices)?;
                write_labels(w, devices, signers)
            }
            Self::StartKeygen { invites, threshold } => {
                w.put(&2u32)?;
                w.put(invites)?;
                w.put(threshold)
            }
            Self::Leave => w.put(&3u32),
            Self::CancelLobby => w.put(&4u32),
            Self::AckKeygen => w.put(&5u32),
        }
    }
}

#[cfg_attr(test, derive(PartialEq))]
/// Recovery lobby commands carried by kind 9003.
pub enum RecoveryLobbyMessage {
    /// Announce that the coordinator is present.
    Presence,
    /// Offer a recoverable share.
    Share {
        /// Device and public share image.
        post: SharePost,
        /// Optional third-party label for a hardware signer.
        signer: Option<ThirdPartySigner>,
    },
    /// Select the posted shares for recovery.
    Finish {
        /// Inner ids of the chosen share posts.
        share_refs: Vec<Id>,
    },
    /// Withdraw from the lobby.
    Leave,
    /// A request by the host or leader to end the lobby.
    CancelLobby,
}

impl Wire for RecoveryLobbyMessage {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        match r.get::<u32>()? {
            0 => Ok(Self::Presence),
            1 => {
                let post: SharePost = r.get()?;
                let signer = r.extension(|r| label(r, &post.device_kind)?.ok_or(Error::Message));
                Ok(Self::Share { post, signer })
            }
            2 => Ok(Self::Finish {
                share_refs: r.get()?,
            }),
            3 => Ok(Self::Leave),
            4 => Ok(Self::CancelLobby),
            _ => Err(Error::Message),
        }
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Presence => w.put(&0u32),
            Self::Share { post, signer } => {
                w.put(&1u32)?;
                w.put(post)?;
                if let Some(s) = signer {
                    require(matches!(post.device_kind, DeviceKind::Frostsnap))?;
                    w.extension(s)?;
                }
                Ok(())
            }
            Self::Finish { share_refs } => {
                w.put(&2u32)?;
                w.put(share_refs)
            }
            Self::Leave => w.put(&3u32),
            Self::CancelLobby => w.put(&4u32),
        }
    }
}
