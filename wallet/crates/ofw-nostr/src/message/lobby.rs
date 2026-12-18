use super::*;
use crate::event::Id;

variants!(DeviceKind {0=>Frostsnap,1=>AppKey});

record!(DeviceRegistration {
    device_id: DeviceId,
    name: String,
    kind: DeviceKind
});
record!(SubchannelInvite{recipient:DeviceId,ciphertext:Vec<u8>});
record!(
    ShareImage {
        index: ShareIndex,
        image: Point
    },
    |s: &ShareImage| {
        small_index(&s.index)?;
        point(&s.image, true)
    }
);
record!(SharePost {
    device_id: DeviceId,
    device_name: String,
    device_kind: DeviceKind,
    share_image: ShareImage,
    needs_consolidation: bool,
});

record!(ThirdPartySigner {
    manufacturer: String,
    model: String
});

impl ThirdPartySigner {
    fn valid(&self) -> bool {
        [&self.manufacturer, &self.model].into_iter().all(|s| {
            (1..=32).contains(&s.len())
                && !s.starts_with(' ')
                && !s.ends_with(' ')
                && s.bytes().all(|c| (b' '..=b'~').contains(&c))
        })
    }
}

type Labels = Vec<Option<ThirdPartySigner>>;

// These fields are advisory. A broken vector loses the extension and
// a readable vector with one bad label loses only that label.
fn labels(r: &mut Reader<'_>, len: usize) -> Labels {
    let Ok(mut labels) = r.get::<Labels>() else {
        return vec![];
    };
    if labels.len() != len {
        return vec![];
    }
    for label in &mut labels {
        if label.as_ref().is_some_and(|s| !s.valid()) {
            *label = None;
        }
    }
    if labels.iter().all(Option::is_none) {
        labels.clear();
    }
    labels
}

#[cfg_attr(test, derive(PartialEq))]
pub enum KeygenLobbyMessage {
    Presence,
    Register {
        devices: Vec<DeviceRegistration>,
        signers: Labels,
    },
    StartKeygen {
        invites: Vec<SubchannelInvite>,
        threshold: u16,
    },
    Leave,
    CancelLobby,
    AckKeygen,
}

impl Wire for KeygenLobbyMessage {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        match r.get::<u32>()? {
            0 => Ok(Self::Presence),
            1 => {
                let devices: Vec<DeviceRegistration> = r.get()?;
                let signers = labels(r, devices.len());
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
                if !signers.is_empty() {
                    require(signers.len() == devices.len())?;
                    require(signers.iter().flatten().all(ThirdPartySigner::valid))?;
                    if signers.iter().any(Option::is_some) {
                        w.put(signers)?;
                    }
                }
                Ok(())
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
pub enum RecoveryLobbyMessage {
    Presence,
    Share {
        post: SharePost,
        signer: Option<ThirdPartySigner>,
    },
    Finish {
        share_refs: Vec<Id>,
    },
    Leave,
    CancelLobby,
}

impl Wire for RecoveryLobbyMessage {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        match r.get::<u32>()? {
            0 => Ok(Self::Presence),
            1 => Ok(Self::Share {
                post: r.get()?,
                signer: r.get().ok().filter(ThirdPartySigner::valid),
            }),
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
                    require(s.valid())?;
                    w.put(s)?;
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
