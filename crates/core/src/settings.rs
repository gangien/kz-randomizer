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
#[repr(u8)]
pub enum GameType {
    CS16 = 0, CS2KZ = 1, CS2Vanilla = 2,
}

impl GameType {
    pub const ALL: [GameType; 3] = [GameType::CS16, GameType::CS2KZ, GameType::CS2Vanilla];
}

impl TryFrom<u8> for GameType {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(GameType::CS16),
            1 => Ok(GameType::CS2KZ),
            2 => Ok(GameType::CS2Vanilla),
            other => Err(other),
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum InputFlags {
    LJRoom = 0, Timer = 1, EmbedTextures = 2, MatchBuild = 3, StrafeRoom = 4,
}

impl InputFlags {
    pub const ALL: [InputFlags; 5] = [
        InputFlags::LJRoom, InputFlags::Timer, InputFlags::EmbedTextures,
        InputFlags::MatchBuild, InputFlags::StrafeRoom,
    ];
}
impl From<InputFlags> for u32 {
    fn from(f: InputFlags) -> u32 {
        f as u32
    }
}


pub const VER_MAJOR: u8 = 0;
pub const VER_MINOR: u8 = 0;
pub const VER_REVISION: u8 = 0;
pub const VER_BUILD: u8 = 0;
pub const MAGIC: &[u8; 2] = b"GA";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputSettings {
    pub magic: [char; 2],
    pub flags: u32,
    pub segments: u8,
    pub game_type: GameType,
    pub major: u8,
    pub minor: u8,
    pub revision: u8,
    pub build: u8,
}

impl InputSettings {

    pub fn new(game_type: GameType, map_type: MapType, difficulty: u8, segments: u8, flags: u32) -> Result<Self, String> {
        Self {
            magic: MAGIC.map(char::from),
            flags,
            segments,
            game_type,
            major: VER_MAJOR,
            minor: VER_MINOR,
            revision: VER_REVISION,
            build: VER_BUILD,
        }.validate()
    }

    pub fn has_flag(&self, flag: InputFlags) -> bool {
        self.flags & (1 << flag as u32) != 0
    }

    pub fn set_flag(&mut self, flag: InputFlags, on: bool) {
        if on {
            self.flags |= 1 << flag as u32;
        } else {
            self.flags &= !(1 << flag as u32);
        }
    }


    pub fn from_base64(text: &str) -> Result<Self, String> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|e| format!("settings string is not valid base64: {e}"))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() < 12 {
            return Err(format!("settings string is too short: {} bytes, expected 12", b.len()));
        }

        let read_u32 = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let read_u8 = |at: usize| b[at];

        if &b[0..2] != MAGIC {
            return Err("settings string has the wrong magic".to_string());
        }

        let game_type = GameType::try_from(read_u8(7)).map_err(|v| format!("unknown game type {v}"))?;
        let ret = Self {
            magic: std::array::from_fn(|i| b[i] as char),
            flags: read_u32(2),
            segments: read_u8(6),
            game_type,
            major: read_u8(8),
            minor: read_u8(9),
            revision: read_u8(10),
            build: read_u8(11),
        };
        ret.validate()
    }

    fn validate(self) -> Result<Self, String> {
        let ret = self;
        if(ret.has_flag(InputFlags::MatchBuild)) {
            if(ret.major != VER_MAJOR || ret.minor != VER_MINOR || ret.revision != VER_REVISION || ret.build != VER_BUILD) {
                return Err(format!("miss matching version.  required: {VER_MAJOR}.{VER_MINOR}.{VER_REVISION}.{VER_BUILD}, found: {}.{}.{}.{}", ret.major, ret.minor, ret.revision, ret.build));
            }
        }

        if(!ret.has_flag(InputFlags::EmbedTextures)) {
            return Err(String::from("flag EmbedTextures must be on"));
        }
        return Ok(ret);
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();

        b.extend(self.magic.iter().map(|&c| c as u8));
        b.extend_from_slice(&self.flags.to_le_bytes());
        b.extend_from_slice(&self.segments.to_le_bytes());
        b.push(self.game_type as u8);
        b.extend_from_slice(&self.major.to_le_bytes());
        b.extend_from_slice(&self.minor.to_le_bytes());
        b.extend_from_slice(&self.revision.to_le_bytes());
        b.extend_from_slice(&self.build.to_le_bytes());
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
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        assert_eq!(settings.to_base64(), "R0EEAAAAAQAAAAAA");

        let settings = InputSettings::new(GameType::CS2KZ, MapType::Mixed, 7, 5, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let copy = InputSettings::from_base64(&settings.to_base64()).unwrap();
        assert_eq!(format!("{settings:?}"), format!("{copy:?}"));
    }

    #[test]
    fn new_rejects_unsupported_flags() {
        assert!(InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 0).is_err());
    }
}
