use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MapType {
    Simple, Block, Bhop, Mixed
}

impl TryFrom<u8> for MapType {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(MapType::Simple),
            1 => Ok(MapType::Block),
            2 => Ok(MapType::Bhop),
            3 => Ok(MapType::Mixed),
            other => Err(other),
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum InputFlags {
    LJRoom = 0, Timer = 1, EmbedTextures = 2, MatchBuild = 3, MatchRevision = 4,
}
impl From<InputFlags> for u32 {
    fn from(f: InputFlags) -> u32 {
        f as u32
    }
}


pub const VER_MAJOR: u32 = 0;
pub const VER_MINOR: u32 = 0;
pub const VER_REVISION: u32 = 0;
pub const VER_BUILD: u32 = 0;
pub const MAGIC: &[u8; 8] = b"KZGARAND";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputSettings {
    pub major: u32,
    pub minor: u32,
    pub revision: u32,
    pub build: u32,
    pub magic: [char; 8],
    pub map_type: MapType,
    pub difficulty: u8,
    pub(crate) segments: u8,
    pub segment_length: u8,
    pub flags: u32,
}

impl InputSettings {

    pub fn new(map_type: MapType, difficulty: u8, segments: u8, segment_length: u8, flags: u32) -> Result<Self, String> {
        Self {
            major: VER_MAJOR,
            minor: VER_MINOR,
            revision: VER_REVISION,
            build: VER_BUILD,
            magic: MAGIC.map(char::from),
            map_type,
            difficulty,
            segments,
            segment_length,
            flags,
        }.validate()
    }

    pub fn has_flag(&self, flag: impl Into<u32>) -> bool {
        self.flags & flag.into() != 0
    }


    pub fn from_base64(text: &str) -> Result<Self, String> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|e| format!("settings string is not valid base64: {e}"))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() < 32 {
            return Err(format!("settings string is too short: {} bytes, expected 32", b.len()));
        }

        let read_u32 = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let read_u8 = |at: usize| b[at];

        if &b[16..24] != MAGIC {
            return Err("settings string has the wrong magic".to_string());
        }

        let map_type = MapType::try_from(b[24]).map_err(|v| format!("unknown map type {v}"))?;
        let ret = Self {
            major: read_u32(0),
            minor: read_u32(4),
            revision: read_u32(8),
            build: read_u32(12),
            magic: std::array::from_fn(|i| b[16 + i] as char),
            map_type,
            difficulty: read_u8(25),
            segments: read_u8(26),
            segment_length: read_u8(27),
            flags: read_u32(28),
        };
        ret.validate()
    }

    fn validate(self) -> Result<Self, String> {
        let ret = self;
        if(ret.has_flag(InputFlags::MatchBuild) || ret.has_flag(InputFlags::MatchRevision)) {
            if(ret.has_flag(InputFlags::MatchBuild)) {
                if(ret.major != VER_MAJOR || ret.minor != VER_MINOR || ret.revision != VER_REVISION || ret.build != VER_BUILD) {
                    return Err(format!("miss matching version.  required: {VER_MAJOR}.{VER_MINOR}.{VER_REVISION}.{VER_BUILD}, found: {}.{}.{}.{}", ret.major, ret.minor, ret.revision, ret.build));
                }
            } else if(ret.major != VER_MAJOR || ret.minor != VER_MINOR || ret.revision != VER_REVISION) {
                return Err(format!("miss matching version.  required: {VER_MAJOR}.{VER_MINOR}.{VER_REVISION}, found: {}.{}.{}", ret.major, ret.minor, ret.revision));
            }
        }
        if(ret.has_flag(InputFlags::LJRoom)) {
            return Err(String::from("flag LJ Room not supported"));
        }
        if(ret.has_flag(InputFlags::Timer)) {
            return Err(String::from("flag Timer not supported"));
        }
        if(!ret.has_flag(InputFlags::EmbedTextures)) {
            return Err(String::from("flag EmbedTextures must be on"));
        }
        return Ok(ret);
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();

        b.extend_from_slice(&self.major.to_le_bytes());
        b.extend_from_slice(&self.minor.to_le_bytes());
        b.extend_from_slice(&self.revision.to_le_bytes());
        b.extend_from_slice(&self.build.to_le_bytes());
        b.extend(self.magic.iter().map(|&c| c as u8));
        b.push(self.map_type as u8);
        b.push(self.difficulty);
        b.extend_from_slice(&self.segments.to_le_bytes());
        b.extend_from_slice(&self.segment_length.to_le_bytes());
        b.extend_from_slice(&self.flags.to_le_bytes());

        b
    }

    pub fn to_base64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_settings_survive_base64() {
        let settings = InputSettings::new(MapType::Simple, 0, 1, 4, InputFlags::EmbedTextures.into()).unwrap();
        assert_eq!(settings.to_base64(), "AAAAAAAAAAAAAAAAAAAAAEtaR0FSQU5EAAABBAIAAAA");

        let settings = InputSettings::new(MapType::Mixed, 7, 5, 9, InputFlags::EmbedTextures.into()).unwrap();
        let copy = InputSettings::from_base64(&settings.to_base64()).unwrap();
        assert_eq!(format!("{settings:?}"), format!("{copy:?}"));
    }

    #[test]
    fn new_rejects_unsupported_flags() {
        assert!(InputSettings::new(MapType::Simple, 0, 1, 4, 0).is_err());
    }
}
