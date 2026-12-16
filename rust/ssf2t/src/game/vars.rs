//! Where the game keeps things. Names match tools/names.tsv.

/// The start of the game's variables: what the original keeps in a5.
pub const G: u32 = 0xff_8000;
/// 16 task slots of 20 hex bytes. Byte 0: state (1 waiting, 4 ready), byte 1: frames to wait.
pub const TASKS: u32 = 0xff_0000;

pub const FRAME: u32 = G + 0x1d;
/// Inputs, active high: kicks and stick+punches of player 1, the same of 2, each followed by the last ones.
pub const P1_INPUT: u32 = G + 0x86;
pub const P1_INPUT_LAST: u32 = G + 0x88;
pub const P2_INPUT: u32 = G + 0x8a;
pub const P2_INPUT_LAST: u32 = G + 0x8c;
pub const OBJ_COUNTS: u32 = G + 0x2be;
pub const OBJ_BANK: u32 = G + 0x2c4;
pub const OBJ_CLEAR: u32 = G + 0x2c6;
pub const HUD_DIRTY: u32 = G + 0x2c7;
pub const OBJ_BANK_READY: u32 = G + 0x2c8;
pub const LINE_SCROLL: u32 = G + 0x2ca;
pub const RND: u32 = G + 0x2d0;
pub const DEBUG: u32 = G + 0x2e3;
/// Bits 0, 1: coin counters; 2, 3: coin locks.
pub const COIN_OUT: u32 = G + 0x2e7;
pub const EEPROM_PINS: u32 = G + 0x34c;

/// The fighters.
pub const P1: u32 = G + 0x44e;
pub const P2: u32 = G + 0x84e;
/// How many calls of the input task go by before it skips one: the game speed.
pub const SPEED: u32 = G + 0xcd3;
pub const SCREEN_SHAKE: u32 = G + 0xddc;
/// The three layers' cameras are objects too.
pub const CAMERA1: u32 = G + 0xe4e;
pub const CAMERA2: u32 = G + 0xece;
pub const CAMERA3: u32 = G + 0xf4e;

pub const HISCORE_NAME: u32 = G + 0x56a6;
pub const HISCORE: u32 = G + 0x571a;
pub const SPEED_SKIP: u32 = G + 0x61ca;

/// Where the last two boxes compared were: x and y of the first, of the second.
pub const BOX_AT: u32 = G - 0x56fc;
pub const SOUND_HEAD: u32 = G - 0x7586;
pub const SOUND_TAIL: u32 = G - 0x7584;
pub const SOUND_QUEUE: u32 = G - 0x7582;

/// Object list in object RAM; the last 201 entries are the HUD's, with a copy in graphics RAM.
pub const OBJ_LIST: u32 = 0x70_8000;
pub const HUD_LIST: u32 = 0x70_8fb0;
pub const HUD_COPY: u32 = 0x91_0000;

/// Fields of an object (fighters, shadows, projectiles, cameras).
pub mod obj {
    pub const ACTIVE: u32 = 0;
    pub const SHOWN: u32 = 1;
    pub const STATE: u32 = 2;
    /// 16.16, as is Y.
    pub const X: u32 = 6;
    pub const Y: u32 = 0xa;
    /// Line of the floor it stands on, for line scroll; 0 none.
    pub const DEPTH: u32 = 0xe;
    pub const LIST: u32 = 0x10;
    /// Facing right.
    pub const FLIP: u32 = 0x12;
    pub const FRAME_FLAGS: u32 = 0x14;
    pub const FRAME_TIME: u32 = 0x18;
    pub const ANIM: u32 = 0x1a;
    pub const KIND: u32 = 0x22;
    /// 0 scroll 2, 2 scroll 1, 4 scroll 3, 80 up: fixed to the screen.
    pub const LAYER: u32 = 0x25;
    pub const HEALTH: u32 = 0x2a;
    pub const HEALTH_LAST: u32 = 0x2c;
    /// Box tables: offsets to the lists for head, body, legs, attack, push.
    pub const BOXES: u32 = 0x34;
    pub const SPEED_X: u32 = 0x3c;
    pub const SPEED_Y: u32 = 0x3e;
    pub const WORLD_X: u32 = 0x44;
    /// Fighters only, from here on. 1 at the left screen edge, 2 at the right.
    pub const AT_WALL: u32 = 0x48;
    pub const THROWING: u32 = 0x63;
    pub const SHAKES: u32 = 0x5a;
    /// Distance to the opponent less both widths.
    pub const GAP: u32 = 0x182;
    pub const HEALTH_SHOWN: u32 = 0x1bc;
    pub const WIDTH: u32 = 0x1c2;
    pub const FACE_RIGHT: u32 = 0x1be;
    pub const METER_SHOWN: u32 = 0x2b3;
    pub const METER: u32 = 0x2b4;
    /// State and counters of the SUPER lettering.
    pub const SUPER_TEXT: u32 = 0x2b9;
    pub const PLAYER2: u32 = 0x381;
    pub const WINS: u32 = 0x390;
    pub const CHARACTER: u32 = 0x391;
    /// The other fighter (low word of its address).
    pub const OTHER: u32 = 0x39e;
}
