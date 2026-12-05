use crate::canvas::RgbaColor;

// Warm retro Aseprite-inspired pixel-art studio palette
pub const COL_WORKSPACE_BG: RgbaColor = RgbaColor::new(28, 25, 36, 255);
pub const COL_OUTLINE: RgbaColor = RgbaColor::new(16, 13, 22, 255);

pub const COL_PANEL_FACE: RgbaColor = RgbaColor::new(56, 51, 68, 255);
pub const COL_PANEL_HI: RgbaColor = RgbaColor::new(82, 75, 98, 255);
pub const COL_PANEL_SH: RgbaColor = RgbaColor::new(37, 33, 46, 255);

pub const COL_WELL_BG: RgbaColor = RgbaColor::new(34, 30, 44, 255);
pub const COL_WELL_HI: RgbaColor = RgbaColor::new(72, 66, 88, 255);
pub const COL_WELL_SH: RgbaColor = RgbaColor::new(22, 19, 29, 255);

pub const COL_BTN_FACE: RgbaColor = RgbaColor::new(71, 65, 86, 255);
pub const COL_BTN_HI: RgbaColor = RgbaColor::new(104, 96, 124, 255);
pub const COL_BTN_SH: RgbaColor = RgbaColor::new(44, 40, 56, 255);

pub const COL_BTN_HOVER_FACE: RgbaColor = RgbaColor::new(86, 79, 104, 255);
pub const COL_BTN_HOVER_HI: RgbaColor = RgbaColor::new(124, 115, 146, 255);

pub const COL_BTN_ACTIVE_FACE: RgbaColor = RgbaColor::new(186, 132, 42, 255);
pub const COL_BTN_ACTIVE_HI: RgbaColor = RgbaColor::new(244, 198, 92, 255);
pub const COL_BTN_ACTIVE_SH: RgbaColor = RgbaColor::new(122, 78, 22, 255);

pub const COL_BTN_DISABLED_FACE: RgbaColor = RgbaColor::new(47, 43, 57, 255);
pub const COL_BTN_DISABLED_TEXT: RgbaColor = RgbaColor::new(108, 102, 122, 255);

pub const COL_TITLEBAR_BG: RgbaColor = RgbaColor::new(98, 72, 138, 255);
pub const COL_TITLEBAR_HI: RgbaColor = RgbaColor::new(134, 104, 178, 255);
pub const COL_TITLEBAR_SH: RgbaColor = RgbaColor::new(62, 44, 92, 255);

pub const COL_TEXT: RgbaColor = RgbaColor::new(236, 232, 244, 255);
pub const COL_TEXT_DIM: RgbaColor = RgbaColor::new(160, 154, 176, 255);
pub const COL_TEXT_DARK: RgbaColor = RgbaColor::new(24, 20, 32, 255);
pub const COL_TEXT_SHADOW: RgbaColor = RgbaColor::new(20, 17, 28, 255);
/// Text selection highlight in inputs.
pub const COL_SELECTION: RgbaColor = RgbaColor::new(98, 72, 138, 255);

pub const COL_ACCENT_GOLD: RgbaColor = RgbaColor::new(244, 180, 27, 255);
pub const COL_STATUS_OK: RgbaColor = RgbaColor::new(118, 214, 124, 255);
pub const COL_STATUS_WARN: RgbaColor = RgbaColor::new(240, 166, 78, 255);
pub const COL_STATUS_ERR: RgbaColor = RgbaColor::new(236, 98, 108, 255);

pub const COL_TOOLTIP_BG: RgbaColor = RgbaColor::new(248, 236, 188, 255);
pub const COL_TOOLTIP_BORDER: RgbaColor = RgbaColor::new(44, 34, 24, 255);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchKind {
    Panel,
    Sunken,
    ButtonNormal,
    ButtonHover,
    ButtonPressed,
    ButtonActive,
    ButtonDisabled,
    TitleBar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Pencil,
    Eraser,
    Eyedropper,
    Bucket,
    Undo,
    Redo,
    Grid,
    EyeOpen,
    EyeClosed,
    Play,
    Pause,
    Plus,
    Trash,
    Export,
    NewCanvas,
    Close,
    Open,
    Home,
    Line,
    Rect,
    Ellipse,
    Select,
    Move,
    Onion,
    Lock,
    Unlock,
    Shade,
}

pub struct Sprite9 {
    pub w: u32,
    pub h: u32,
    pub border: u32,
    pub pixels: Vec<RgbaColor>,
}

impl Sprite9 {
    fn new(w: u32, h: u32, border: u32, fill: RgbaColor) -> Self {
        Self {
            w,
            h,
            border,
            pixels: vec![fill; (w * h) as usize],
        }
    }

    fn set(&mut self, x: u32, y: u32, c: RgbaColor) {
        if x < self.w && y < self.h {
            self.pixels[(y * self.w + x) as usize] = c;
        }
    }

    pub fn get(&self, x: u32, y: u32) -> RgbaColor {
        self.pixels[(y * self.w + x) as usize]
    }
}

fn build_bevel_patch(
    face: RgbaColor,
    hi: RgbaColor,
    sh: RgbaColor,
    outline: RgbaColor,
    sunken: bool,
) -> Sprite9 {
    // 9x9 pixel-art 9-slice patch with 3px border (1px outline + 1px bevel + 1px inner)
    let mut s = Sprite9::new(9, 9, 3, face);
    for i in 0..9 {
        s.set(i, 0, outline);
        s.set(i, 8, outline);
        s.set(0, i, outline);
        s.set(8, i, outline);
    }
    let (tl, br) = if sunken { (sh, hi) } else { (hi, sh) };
    for i in 1..8 {
        s.set(i, 1, tl);
        s.set(1, i, tl);
    }
    for i in 1..8 {
        s.set(i, 7, br);
        s.set(7, i, br);
    }
    // Crisp corner bevel accent
    s.set(1, 7, face);
    s.set(7, 1, face);
    s
}

pub struct SkinAtlas {
    pub panel: Sprite9,
    pub sunken: Sprite9,
    pub btn_normal: Sprite9,
    pub btn_hover: Sprite9,
    pub btn_pressed: Sprite9,
    pub btn_active: Sprite9,
    pub btn_disabled: Sprite9,
    pub titlebar: Sprite9,
}

impl Default for SkinAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl SkinAtlas {
    pub fn new() -> Self {
        Self {
            panel: build_bevel_patch(
                COL_PANEL_FACE,
                COL_PANEL_HI,
                COL_PANEL_SH,
                COL_OUTLINE,
                false,
            ),
            sunken: build_bevel_patch(
                COL_WELL_BG,
                COL_WELL_HI,
                COL_WELL_SH,
                COL_OUTLINE,
                true,
            ),
            btn_normal: build_bevel_patch(
                COL_BTN_FACE,
                COL_BTN_HI,
                COL_BTN_SH,
                COL_OUTLINE,
                false,
            ),
            btn_hover: build_bevel_patch(
                COL_BTN_HOVER_FACE,
                COL_BTN_HOVER_HI,
                COL_BTN_SH,
                COL_OUTLINE,
                false,
            ),
            btn_pressed: build_bevel_patch(
                COL_BTN_SH,
                COL_BTN_HI,
                COL_OUTLINE,
                COL_OUTLINE,
                true,
            ),
            btn_active: build_bevel_patch(
                COL_BTN_ACTIVE_FACE,
                COL_BTN_ACTIVE_HI,
                COL_BTN_ACTIVE_SH,
                COL_OUTLINE,
                false,
            ),
            btn_disabled: build_bevel_patch(
                COL_BTN_DISABLED_FACE,
                COL_PANEL_FACE,
                COL_PANEL_SH,
                COL_OUTLINE,
                false,
            ),
            titlebar: build_bevel_patch(
                COL_TITLEBAR_BG,
                COL_TITLEBAR_HI,
                COL_TITLEBAR_SH,
                COL_OUTLINE,
                false,
            ),
        }
    }

    pub fn patch(&self, kind: PatchKind) -> &Sprite9 {
        match kind {
            PatchKind::Panel => &self.panel,
            PatchKind::Sunken => &self.sunken,
            PatchKind::ButtonNormal => &self.btn_normal,
            PatchKind::ButtonHover => &self.btn_hover,
            PatchKind::ButtonPressed => &self.btn_pressed,
            PatchKind::ButtonActive => &self.btn_active,
            PatchKind::ButtonDisabled => &self.btn_disabled,
            PatchKind::TitleBar => &self.titlebar,
        }
    }
}

// 9x9 crisp pixel-art icons ('.' = transparent, '#' = fg, 'o' = accent)
pub fn icon_bitmap(kind: IconKind) -> &'static [&'static str; 9] {
    match kind {
        IconKind::Pencil => &[
            "......oo.",
            ".....o##o",
            "....###o.",
            "...###...",
            "..###....",
            ".###.....",
            ".##......",
            "##.......",
            ".........",
        ],
        IconKind::Eraser => &[
            ".........",
            "....####.",
            "...#####.",
            "..###ooo.",
            ".###ooo..",
            ".##ooo...",
            ".oooo....",
            "..oo.....",
            ".........",
        ],
        IconKind::Eyedropper => &[
            "......##.",
            ".....####",
            "....##oo.",
            "...#oo...",
            "..#o#....",
            ".#o#.....",
            ".##......",
            "#........",
            ".........",
        ],
        IconKind::Bucket => &[
            "...##....",
            "..#..#...",
            ".######..",
            ".#####oo.",
            "..###.oo.",
            "...#..oo.",
            "......oo.",
            ".......o.",
            ".........",
        ],
        IconKind::Undo => &[
            ".........",
            "...#.....",
            "..##.....",
            ".######..",
            "..##...#.",
            "...#....#",
            "........#",
            ".....###.",
            ".........",
        ],
        IconKind::Redo => &[
            ".........",
            ".....#...",
            ".....##..",
            "..######.",
            ".#...##..",
            "#....#...",
            "#........",
            ".###.....",
            ".........",
        ],
        IconKind::Grid => &[
            ".#..#..#.",
            "#########",
            ".#..#..#.",
            ".#..#..#.",
            "#########",
            ".#..#..#.",
            ".#..#..#.",
            "#########",
            ".#..#..#.",
        ],
        IconKind::EyeOpen => &[
            ".........",
            "..#####..",
            ".#.....#.",
            "#..ooo..#",
            "#..o#o..#",
            "#..ooo..#",
            ".#.....#.",
            "..#####..",
            ".........",
        ],
        IconKind::EyeClosed => &[
            ".........",
            ".........",
            ".........",
            "#.......#",
            ".#######.",
            "..#.#.#..",
            ".........",
            ".........",
            ".........",
        ],
        IconKind::Play => &[
            "..#......",
            "..##.....",
            "..###....",
            "..####...",
            "..#####..",
            "..####...",
            "..###....",
            "..##.....",
            "..#......",
        ],
        IconKind::Pause => &[
            ".........",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".........",
        ],
        IconKind::Plus => &[
            ".........",
            "....#....",
            "....#....",
            "....#....",
            ".#######.",
            "....#....",
            "....#....",
            "....#....",
            ".........",
        ],
        IconKind::Trash => &[
            "...###...",
            ".#######.",
            "..#####..",
            "..#.#.#..",
            "..#.#.#..",
            "..#.#.#..",
            "..#.#.#..",
            "..#####..",
            ".........",
        ],
        IconKind::Export => &[
            "....#....",
            "...###...",
            "..#####..",
            "....#....",
            "....#....",
            ".#.....#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Open => &[
            ".........",
            "###......",
            "#..####..",
            "#......#.",
            "#.oooooo#",
            "#o.....o.",
            "#o....o..",
            "########.",
            ".........",
        ],
        IconKind::Line => &[
            ".........",
            ".......o.",
            "......##.",
            ".....##..",
            "....##...",
            "...##....",
            "..##.....",
            ".o.......",
            ".........",
        ],
        IconKind::Rect => &[
            ".........",
            ".#######.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Ellipse => &[
            ".........",
            "...###...",
            "..#...#..",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            "..#...#..",
            "...###...",
            ".........",
        ],
        IconKind::Select => &[
            ".........",
            ".##.##.#.",
            ".#.......",
            ".......#.",
            ".#.......",
            ".......#.",
            ".#.......",
            ".#.##.##.",
            ".........",
        ],
        IconKind::Move => &[
            "....#....",
            "...###...",
            "....#....",
            ".#..#..#.",
            "#########",
            ".#..#..#.",
            "....#....",
            "...###...",
            "....#....",
        ],
        IconKind::Shade => &[
            ".........",
            "...###...",
            "..#...#..",
            ".#....o#.",
            ".#...oo#.",
            ".#..ooo#.",
            "..#ooo#..",
            "...###...",
            ".........",
        ],
        IconKind::Onion => &[
            ".........",
            ".ooo.....",
            "o...o....",
            "o..###...",
            "o.#o..#..",
            ".o#....#.",
            "..#....#.",
            "...####..",
            ".........",
        ],
        IconKind::Lock => &[
            "...###...",
            "..#...#..",
            "..#...#..",
            ".#######.",
            ".#ooooo#.",
            ".#oo#oo#.",
            ".#ooooo#.",
            ".#######.",
            ".........",
        ],
        IconKind::Unlock => &[
            "...###...",
            "..#...#..",
            "......#..",
            ".#######.",
            ".#.....#.",
            ".#..#..#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Home => &[
            "....#....",
            "...#o#...",
            "..#ooo#..",
            ".#ooooo#.",
            "#########",
            ".#.....#.",
            ".#.##..#.",
            ".#.##..#.",
            ".#######.",
        ],
        IconKind::NewCanvas => &[
            ".#####...",
            ".#...##..",
            ".#....##.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Close => &[
            ".........",
            ".##...##.",
            "..##.##..",
            "...###...",
            "....#....",
            "...###...",
            "..##.##..",
            ".##...##.",
            ".........",
        ],
    }
}
