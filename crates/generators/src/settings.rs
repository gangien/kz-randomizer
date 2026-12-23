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

    // The timer of a CS2 KZ map starts in its first jump room, so it needs one
    pub fn min_segments(self) -> u8 {
        if self == GameType::CS2KZ { 2 } else { 0 }
    }

    // CS 1.6 can't load a map with more than 64 blocks of lightmaps (AllocBlock in the log of the compiler)
    pub fn max_segments(self, length: Length) -> u8 {
        if self == GameType::CS16 && length == Length::Max { 18 } else { MAX_SEGMENTS }
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Length {
    Min = 0,
    #[default]
    Medium = 1,
    Long = 2,
    Max = 3,
}

impl Length {
    pub const ALL: [Length; 4] = [Length::Min, Length::Medium, Length::Long, Length::Max];
}

impl TryFrom<u8> for Length {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Length::Min),
            1 => Ok(Length::Medium),
            2 => Ok(Length::Long),
            3 => Ok(Length::Max),
            other => Err(other),
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum InputFlags {
    LJRoom = 0, Timer = 1, EmbedTextures = 2, MatchBuild = 3, StrafeRoom = 4, LadderRoom = 5,
}

impl InputFlags {
    pub const ALL: [InputFlags; 6] = [
        InputFlags::LJRoom, InputFlags::Timer, InputFlags::EmbedTextures,
        InputFlags::MatchBuild, InputFlags::StrafeRoom, InputFlags::LadderRoom,
    ];
}
impl InputFlags {
    // The timer is only for CS 1.6. CS2 KZ maps always have their own.
    pub fn is_for(self, game_type: GameType) -> bool {
        self != InputFlags::Timer || game_type == GameType::CS16
    }
}
impl From<InputFlags> for u32 {
    fn from(f: InputFlags) -> u32 {
        f as u32
    }
}


// The program's version, from the Cargo.toml of the workspace. That's the only place to change it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// Its numbers, for the settings string. Cargo only has three.
pub const VER_MAJOR: u8 = version_number(env!("CARGO_PKG_VERSION_MAJOR"));
pub const VER_MINOR: u8 = version_number(env!("CARGO_PKG_VERSION_MINOR"));
pub const VER_REVISION: u8 = version_number(env!("CARGO_PKG_VERSION_PATCH"));
pub const VER_BUILD: u8 = 0;

const fn version_number(text: &str) -> u8 {
    match u8::from_str_radix(text, 10) {
        Ok(number) => number,
        Err(_) => panic!("every number in the version has to be below 256"),
    }
}

pub const MAGIC: &[u8; 2] = b"GA";
pub const MAX_SEGMENTS: u8 = 25;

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
    pub length: Length,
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
            length: Length::default(),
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


    // For settings that were changed here, after they came from another version
    pub fn set_current_version(&mut self) {
        (self.major, self.minor, self.revision, self.build) = (VER_MAJOR, VER_MINOR, VER_REVISION, VER_BUILD);
    }

    // Also changes what the new game can't have
    pub fn set_game_type(&mut self, game_type: GameType) {
        self.game_type = game_type;
        self.segments = self.segments.clamp(game_type.min_segments(), game_type.max_segments(self.length));
        for flag in InputFlags::ALL {
            if !flag.is_for(game_type) {
                self.set_flag(flag, false);
            }
        }
    }

    pub fn set_length(&mut self, length: Length) {
        self.length = length;
        self.segments = self.segments.min(self.game_type.max_segments(length));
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
        // Strings from before 0.1.3 end here
        let length = match b.get(12) {
            Some(&v) => Length::try_from(v).map_err(|v| format!("unknown length {v}"))?,
            None => Length::default(),
        };
        let ret = Self {
            magic: std::array::from_fn(|i| b[i] as char),
            flags: read_u32(2),
            segments: read_u8(6),
            game_type,
            major: read_u8(8),
            minor: read_u8(9),
            revision: read_u8(10),
            build: read_u8(11),
            length,
        };
        ret.validate()
    }

    fn validate(self) -> Result<Self, String> {
        let ret = self;
        if(ret.has_flag(InputFlags::MatchBuild)) {
            if(ret.major != VER_MAJOR || ret.minor != VER_MINOR || ret.revision != VER_REVISION || ret.build != VER_BUILD) {
                return Err(format!("these settings only work in version {}.{}.{}, and this is version {VERSION}", ret.major, ret.minor, ret.revision));
            }
        }

        let most = ret.game_type.max_segments(ret.length);
        if ret.segments > most {
            return Err(format!("too many segments: {}, a {:?} map with length {:?} can have at most {most}", ret.segments, ret.game_type, ret.length));
        }

        let fewest = ret.game_type.min_segments();
        if ret.segments < fewest {
            return Err(format!("too few segments: {}, a {:?} map needs at least {fewest}", ret.segments, ret.game_type));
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
        b.push(self.length as u8);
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
        assert_eq!(InputSettings { major: 1, minor: 2, revision: 3, build: 0, ..settings }.to_base64(), "R0EEAAAAAQABAgMAAQ");

        let settings = InputSettings::new(GameType::CS2KZ, MapType::Mixed, 7, 5, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let copy = InputSettings::from_base64(&settings.to_base64()).unwrap();
        assert_eq!(format!("{settings:?}"), format!("{copy:?}"));
    }

    #[test]
    fn every_length_survives_base64() {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        for length in Length::ALL {
            let settings = InputSettings { length, ..settings };
            assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));
        }

        let mut bytes = settings.to_bytes();
        bytes[12] = 4;
        assert_eq!(InputSettings::from_bytes(&bytes), Err("unknown length 4".to_string()));
    }

    #[test]
    fn strings_without_a_length_still_work() {
        let settings = InputSettings::from_base64("R0EEAAAAAQABAgMA").unwrap();
        assert_eq!((settings.segments, settings.revision, settings.length), (1, 3, Length::Medium));
    }

    #[test]
    fn new_rejects_unsupported_flags() {
        assert!(InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 0).is_err());
    }

    #[test]
    fn match_build_only_accepts_this_version() {
        assert!(VERSION.starts_with(&format!("{VER_MAJOR}.{VER_MINOR}.{VER_REVISION}")));
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::MatchBuild as u32;
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, flags).unwrap();
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));

        for number in 0..4 {
            let mut other = settings;
            let changed = [&mut other.major, &mut other.minor, &mut other.revision, &mut other.build];
            *changed.into_iter().nth(number).unwrap() ^= 1;
            assert!(InputSettings::from_base64(&other.to_base64()).is_err(), "number {number} isn't checked");

            // Without "Match build version", the string still works
            let mut unlocked = other;
            unlocked.set_flag(InputFlags::MatchBuild, false);
            assert_eq!(InputSettings::from_base64(&unlocked.to_base64()), Ok(unlocked));

            other.set_current_version();
            assert_eq!(other, settings);
        }

        let other = InputSettings { major: 255, minor: 1, revision: 2, ..settings };
        let error = format!("these settings only work in version 255.1.2, and this is version {VERSION}");
        assert_eq!(InputSettings::from_base64(&other.to_base64()), Err(error));
    }

    #[test]
    fn cs2kz_maps_need_a_room_to_start_the_timer_in() {
        let with = |game_type, segments| InputSettings::new(game_type, MapType::Simple, 0, segments, 1 << InputFlags::EmbedTextures as u32);
        assert_eq!(with(GameType::CS2KZ, 1), Err("too few segments: 1, a CS2KZ map needs at least 2".to_string()));
        assert!(with(GameType::CS2KZ, 2).is_ok());
        assert!(with(GameType::CS16, 1).is_ok() && with(GameType::CS2Vanilla, 1).is_ok());
    }

    #[test]
    fn the_longest_cs16_maps_have_fewer_segments() {
        let flags = 1 << InputFlags::EmbedTextures as u32;
        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, MAX_SEGMENTS, flags).unwrap();
        settings.set_length(Length::Long);
        assert_eq!(settings.segments, MAX_SEGMENTS);

        let too_long = InputSettings { length: Length::Max, ..settings };
        let error = "too many segments: 25, a CS16 map with length Max can have at most 18".to_string();
        assert_eq!(InputSettings::from_base64(&too_long.to_base64()), Err(error));

        settings.set_length(Length::Max);
        assert_eq!(settings.segments, 18);
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));

        let mut settings = InputSettings { game_type: GameType::CS2KZ, ..too_long };
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));
        settings.set_game_type(GameType::CS16);
        assert_eq!(settings.segments, 18);
    }

    #[test]
    fn another_game_only_changes_what_it_cannot_have() {
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::Timer as u32 | 1 << InputFlags::LJRoom as u32;
        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, flags).unwrap();

        settings.set_game_type(GameType::CS2KZ);
        assert_eq!((settings.game_type, settings.segments), (GameType::CS2KZ, 2));
        let on: Vec<InputFlags> = InputFlags::ALL.into_iter().filter(|flag| settings.has_flag(*flag)).collect();
        assert_eq!(on, [InputFlags::LJRoom, InputFlags::EmbedTextures]);
        assert!(InputSettings::from_base64(&settings.to_base64()).is_ok());

        settings.segments = 9;
        settings.set_game_type(GameType::CS16);
        assert_eq!(settings.segments, 9);
    }
}
