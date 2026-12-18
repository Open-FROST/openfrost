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
        if let Some(label) = signer {
            require(matches!(device.kind, DeviceKind::Frostsnap) && label.valid())?;
        }
    }
    if signers.iter().any(Option::is_some) {
        w.extension(signers)?;
    }
    Ok(())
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
                    require(matches!(post.device_kind, DeviceKind::Frostsnap) && s.valid())?;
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
