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
    pub fn max_jump_segments(self, length: Length) -> u8 {
        match (self, length) {
            (GameType::CS16, Length::Long) => 17,
            _ => MAX_JUMP_SEGMENTS,
        }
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
}

impl Length {
    pub const ALL: [Length; 3] = [Length::Min, Length::Medium, Length::Long];
}

impl TryFrom<u8> for Length {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Length::Min),
            1 => Ok(Length::Medium),
            2 => Ok(Length::Long),
            other => Err(other),
        }
    }
}


// Everything that can make a jump room. The numbers are their bits in the settings string, so a new one has to get a new
// number, and the others have to keep theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GeneratorType {
    Wander = 0, Column = 1, Rhythm = 2, Tree = 3, Evolve = 4, Chunks = 5, Wfc = 6, Mission = 7, Ghost = 8,
    Maze = 9,
    Bhop = 10,
}

impl GeneratorType {
    pub const ALL: [GeneratorType; 11] = [
        GeneratorType::Wander, GeneratorType::Column, GeneratorType::Rhythm,
        GeneratorType::Tree, GeneratorType::Evolve, GeneratorType::Chunks,
        GeneratorType::Wfc, GeneratorType::Mission, GeneratorType::Ghost,
        GeneratorType::Maze,
        GeneratorType::Bhop,
    ];

    fn every_bit() -> u32 {
        Self::ALL.iter().fold(0, |bits, generator| bits | 1 << *generator as u32)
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

// The seed as eight bytes, lowest first, like the numbers in the settings string. That's always 11 characters, which can
// all be in a file name.
pub fn seed_to_base64(seed: u64) -> String {
    URL_SAFE_NO_PAD.encode(seed.to_le_bytes())
}

pub const MAGIC: &[u8; 2] = b"GA";
pub const MIN_JUMP_SEGMENTS: u8 = 1;
pub const MAX_JUMP_SEGMENTS: u8 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputSettings {
    pub magic: [char; 2],
    pub flags: u32,
    pub jump_segments: u8,
    pub game_type: GameType,
    pub major: u8,
    pub minor: u8,
    pub revision: u8,
    pub build: u8,
    pub length: Length,
    // One bit for each GeneratorType that can be picked
    pub generators: u32,
}

impl InputSettings {

    pub fn new(game_type: GameType, map_type: MapType, difficulty: u8, jump_segments: u8, flags: u32) -> Result<Self, String> {
        Self {
            magic: MAGIC.map(char::from),
            flags,
            jump_segments,
            game_type,
            major: VER_MAJOR,
            minor: VER_MINOR,
            revision: VER_REVISION,
            build: VER_BUILD,
            length: Length::default(),
            generators: GeneratorType::every_bit(),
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

    pub fn has_generator(&self, generator: GeneratorType) -> bool {
        self.generators & (1 << generator as u32) != 0
    }

    pub fn set_generator(&mut self, generator: GeneratorType, on: bool) {
        if on {
            self.generators |= 1 << generator as u32;
        } else {
            self.generators &= !(1 << generator as u32);
        }
    }


    // For settings that were changed here, after they came from another version
    pub fn set_current_version(&mut self) {
        (self.major, self.minor, self.revision, self.build) = (VER_MAJOR, VER_MINOR, VER_REVISION, VER_BUILD);
    }

    // Also changes what the new game can't have
    pub fn set_game_type(&mut self, game_type: GameType) {
        self.game_type = game_type;
        self.jump_segments = self.jump_segments.min(game_type.max_jump_segments(self.length));
    }

    pub fn set_length(&mut self, length: Length) {
        self.length = length;
        self.jump_segments = self.jump_segments.min(self.game_type.max_jump_segments(length));
    }

    pub fn from_base64(text: &str) -> Result<Self, String> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|e| format!("settings string is not valid base64: {e}"))?;
        Self::from_bytes(&bytes)
    }

    // A warning when a settings string comes from another version. It doesn't have to be one that works in this version.
    pub fn version_warning(text: &str) -> Option<String> {
        let bytes = URL_SAFE_NO_PAD.decode(text.trim()).ok().filter(|b| b.starts_with(MAGIC))?;
        let &[major, minor, revision, build] = bytes.get(8..12)? else { return None };
        if (major, minor, revision, build) == (VER_MAJOR, VER_MINOR, VER_REVISION, VER_BUILD) {
            return None;
        }
        Some(format!("Made by version {major}.{minor}.{revision}, but this is {VERSION}. The same seed can give another map."))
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
        // And ones from before 0.1.9 end here, when every generator could be picked
        let generators = match b.len() {
            ..=13 => GeneratorType::every_bit(),
            14..=16 => return Err(format!("settings string is too short: {} bytes, expected 17", b.len())),
            _ => read_u32(13),
        };
        let ret = Self {
            magic: std::array::from_fn(|i| b[i] as char),
            flags: read_u32(2),
            jump_segments: read_u8(6),
            game_type,
            major: read_u8(8),
            minor: read_u8(9),
            revision: read_u8(10),
            build: read_u8(11),
            length,
            generators,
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

        let most = ret.game_type.max_jump_segments(ret.length);
        if ret.jump_segments > most {
            return Err(format!("too many jump segments: {}, a {:?} map with length {:?} can have at most {most}", ret.jump_segments, ret.game_type, ret.length));
        }

        if ret.jump_segments < MIN_JUMP_SEGMENTS {
            return Err(format!("too few jump segments: {}, a map needs at least {MIN_JUMP_SEGMENTS}", ret.jump_segments));
        }

        if(!ret.has_flag(InputFlags::EmbedTextures)) {
            return Err(String::from("flag EmbedTextures must be on"));
        }

        if ret.generators & !GeneratorType::every_bit() != 0 {
            return Err(format!("these settings have a generator that version {VERSION} doesn't have"));
        }

        if !GeneratorType::ALL.into_iter().any(|generator| ret.has_generator(generator) && generator.supports(ret.game_type)) {
            return Err(format!("no generator is on that can make {:?} maps", ret.game_type));
        }
        return Ok(ret);
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();

        b.extend(self.magic.iter().map(|&c| c as u8));
        b.extend_from_slice(&self.flags.to_le_bytes());
        b.extend_from_slice(&self.jump_segments.to_le_bytes());
        b.push(self.game_type as u8);
        b.extend_from_slice(&self.major.to_le_bytes());
        b.extend_from_slice(&self.minor.to_le_bytes());
        b.extend_from_slice(&self.revision.to_le_bytes());
        b.extend_from_slice(&self.build.to_le_bytes());
        b.push(self.length as u8);
        b.extend_from_slice(&self.generators.to_le_bytes());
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
        assert_eq!(InputSettings { major: 1, minor: 2, revision: 3, build: 0, generators: 0x1ff, ..settings }.to_base64(), "R0EEAAAAAQABAgMAAf8BAAA");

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
        // This was Max, before 0.1.9
        bytes[12] = 3;
        assert_eq!(InputSettings::from_bytes(&bytes), Err("unknown length 3".to_string()));
    }

    #[test]
    fn strings_without_a_length_still_work() {
        let settings = InputSettings::from_base64("R0EEAAAAAQABAgMA").unwrap();
        assert_eq!((settings.jump_segments, settings.revision, settings.length), (1, 3, Length::Medium));
    }

    #[test]
    fn strings_without_generators_have_all_of_them() {
        for old in ["R0EEAAAAAQABAgMA", "R0EEAAAAAQABAgMAAQ"] {
            let settings = InputSettings::from_base64(old).unwrap();
            assert!(GeneratorType::ALL.into_iter().all(|generator| settings.has_generator(generator)), "{old}");
        }
    }

    #[test]
    fn every_choice_of_generators_survives_base64() {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        for bits in 1..1 << GeneratorType::ALL.len() {
            let mut chosen = settings;
            for (i, generator) in GeneratorType::ALL.into_iter().enumerate() {
                chosen.set_generator(generator, bits >> i & 1 == 1);
            }
            let copy = InputSettings::from_base64(&chosen.to_base64()).unwrap();
            assert_eq!(copy, chosen);
            assert!(GeneratorType::ALL.into_iter().enumerate().all(|(i, generator)| copy.has_generator(generator) == (bits >> i & 1 == 1)));
        }
    }

    #[test]
    fn generators_keep_their_bits() {
        let bits = GeneratorType::ALL.map(|generator| (format!("{generator:?}"), generator as u32));
        let saved = [
            ("Wander", 0), ("Column", 1), ("Rhythm", 2), ("Tree", 3), ("Evolve", 4), ("Chunks", 5), ("Wfc", 6), ("Mission", 7), ("Ghost", 8),
            ("Maze", 9), ("Bhop", 10),
        ];
        for (name, i) in saved {
            assert!(bits.contains(&(name.to_string(), i)), "old settings strings have {name} at bit {i}");
        }
    }

    #[test]
    fn a_game_needs_one_of_its_own_generators() {
        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        for generator in GeneratorType::ALL {
            settings.set_generator(generator, generator == GeneratorType::Ghost);
        }
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));

        // Another game doesn't change them, so nothing is lost by going back
        settings.set_game_type(GameType::CS2KZ);
        let error = |game: &str| Err(format!("no generator is on that can make {game} maps"));
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), error("CS2KZ"));
        settings.set_generator(GeneratorType::Wander, true);
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));

        let none = InputSettings { game_type: GameType::CS16, generators: 0, ..settings };
        assert_eq!(InputSettings::from_base64(&none.to_base64()), error("CS16"));
    }

    #[test]
    fn unknown_or_missing_bits_for_generators_are_errors() {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        let newer = InputSettings { generators: settings.generators | 1 << 31, ..settings };
        assert_eq!(InputSettings::from_base64(&newer.to_base64()), Err(format!("these settings have a generator that version {VERSION} doesn't have")));

        for length in 14..17 {
            let error = format!("settings string is too short: {length} bytes, expected 17");
            assert_eq!(InputSettings::from_bytes(&settings.to_bytes()[..length]), Err(error));
        }
    }

    #[test]
    fn every_seed_has_its_own_base64() {
        assert_eq!(seed_to_base64(0), "AAAAAAAAAAA");
        assert_eq!(seed_to_base64(u64::MAX), "__________8");
        for seed in [0, 1, 1234, 1798098189, 1 << 63, u64::MAX] {
            let text = seed_to_base64(seed);
            assert_eq!(text.len(), 11);
            assert_eq!(URL_SAFE_NO_PAD.decode(&text).unwrap(), seed.to_le_bytes());
        }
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
    fn settings_from_another_version_give_a_warning() {
        let settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
        assert_eq!(InputSettings::version_warning(&format!(" {} ", settings.to_base64())), None);
        for number in 0..4 {
            let mut other = settings;
            let changed = [&mut other.major, &mut other.minor, &mut other.revision, &mut other.build];
            *changed.into_iter().nth(number).unwrap() ^= 1;
            assert!(InputSettings::version_warning(&other.to_base64()).is_some(), "number {number} isn't checked");
        }

        // Also when this version can't use them, because of a generator it doesn't have or because they're locked
        let mut newer = InputSettings { major: 255, minor: 1, revision: 2, generators: u32::MAX, ..settings };
        newer.set_flag(InputFlags::MatchBuild, true);
        assert!(InputSettings::from_base64(&newer.to_base64()).is_err());
        let warning = InputSettings::version_warning(&newer.to_base64()).unwrap();
        assert!(warning.contains("by version 255.1.2") && warning.contains(VERSION), "{warning}");

        for not_settings in ["", "nonsense", &settings.to_base64()[..10], &URL_SAFE_NO_PAD.encode([1; 17])] {
            assert_eq!(InputSettings::version_warning(not_settings), None, "{not_settings}");
        }
    }

    #[test]
    fn every_map_needs_a_jump_room() {
        for game_type in GameType::ALL {
            let with = |jump_segments| InputSettings::new(game_type, MapType::Simple, 0, jump_segments, 1 << InputFlags::EmbedTextures as u32);
            assert_eq!(with(0), Err("too few jump segments: 0, a map needs at least 1".to_string()));
            assert!(with(1).is_ok());
        }
    }

    #[test]
    fn the_longest_cs16_maps_have_fewer_rooms() {
        let flags = 1 << InputFlags::EmbedTextures as u32;
        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, MAX_JUMP_SEGMENTS, flags).unwrap();
        settings.set_length(Length::Min);
        assert_eq!(settings.jump_segments, MAX_JUMP_SEGMENTS);

        let too_long = InputSettings { length: Length::Long, ..settings };
        let error = "too many jump segments: 25, a CS16 map with length Long can have at most 17".to_string();
        assert_eq!(InputSettings::from_base64(&too_long.to_base64()), Err(error));

        settings.set_length(Length::Long);
        assert_eq!(settings.jump_segments, 17);
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));

        let mut settings = InputSettings { game_type: GameType::CS2KZ, ..too_long };
        assert_eq!(InputSettings::from_base64(&settings.to_base64()), Ok(settings));
        settings.set_game_type(GameType::CS16);
        assert_eq!(settings.jump_segments, 17);
    }

    #[test]
    fn another_game_only_changes_what_it_cannot_have() {
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::Timer as u32 | 1 << InputFlags::LJRoom as u32;
        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, 1, flags).unwrap();

        settings.set_game_type(GameType::CS2KZ);
        assert_eq!((settings.game_type, settings.jump_segments), (GameType::CS2KZ, 1));
        assert_eq!(settings.flags, flags);
        assert!(InputSettings::from_base64(&settings.to_base64()).is_ok());

        settings.jump_segments = 9;
        settings.set_game_type(GameType::CS16);
        assert_eq!(settings.jump_segments, 9);
    }
}
