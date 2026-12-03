//! Symbol constants for every shared symbol the converter names.
//!
//! Each is declared once via the `syms!` macro as a typed [`Sid`]. No
//! symbol catalog is in the tree: the identifier is hand-written and the
//! number is the whole definition. The SID for a new symbol comes from an
//! outside reference, and nothing checks a new number against its name.
//! What is checked: `Sid::new` runs in a const, so a number outside the
//! system + YJ_symbols range fails the build, and a test asserts no two
//! constants share a SID.

use crate::value::Sid;

macro_rules! syms {
    ($($(#[$doc:meta])* $c:ident = $sid:literal;)*) => {
        $(
            $(#[$doc])*
            pub const $c: Sid = Sid::new($sid);
        )*
        /// (identifier, SID) for every declared constant.
        #[cfg(test)]
        const ALL: &[(&str, u32)] = &[$((stringify!($c), $sid)),*];
    };
}

syms! {
    // system symbols: the doc symbol table's own fields and annotation;
    // `version` and `max_id` are also ordinary fragment field names
    ION_SYMBOL_TABLE = 3;
    NAME = 4;
    VERSION = 5;
    IMPORTS = 6;
    SYMBOLS = 7;
    MAX_ID = 8;

    // dimensions and style-ish fields
    WIDTH = 56;
    HEIGHT = 57;
    FIXED_WIDTH = 66;
    FIXED_HEIGHT = 67;
    FLOAT = 140;
    PAGE_TEMPLATES = 141;
    OFFSET = 143;
    CONTENT_LIST = 146;
    ID = 155;
    LAYOUT = 156;
    TYPE = 159;

    // resources
    FORMAT = 161;
    MIME = 162;
    EXTERNAL_RESOURCE = 164;
    LOCATION = 165;
    RESOURCE_WIDTH = 422;
    RESOURCE_HEIGHT = 423;
    RESOURCE_NAME = 175;
    THUMBNAILS = 214;
    JPG = 285;
    PNG = 284;

    // reading order / sections / storylines
    READING_ORDERS = 169;
    SECTIONS = 170;
    SECTION_NAME = 174;
    STORY_NAME = 176;
    READING_ORDER_NAME = 178;
    DEFAULT = 351;
    SECTION = 260;
    STORYLINE = 259;
    CONTAINER = 270;
    IMAGE = 271;
    CENTER = 320;
    SCALE_FIT = 326;
    VIRTUAL_PANEL = 434;
    PAGE_SPREAD = 437;
    ENABLED = 441;
    SIZING_BOUNDS = 546;
    CONTENT_BOUNDS = 377;

    // document_data / metadata
    DOCUMENT_DATA = 538;
    DIRECTION = 192;
    RTL = 375;
    LTR = 376;
    WRITING_MODE = 560;
    HORIZONTAL_TB = 557;
    METADATA = 258;
    BOOK_METADATA = 490;
    CATEGORISED_METADATA = 491;
    KEY = 492;
    CATEGORY = 495;
    VALUE = 307;

    // content_features
    CONTENT_FEATURES = 585;
    NAMESPACE = 586;
    MAJOR_VERSION = 587;
    MINOR_VERSION = 588;
    VERSION_INFO = 589;
    FEATURES = 590;

    // navigation
    BOOK_NAVIGATION = 389;
    NAV_CONTAINER = 391;
    NAV_CONTAINERS = 392;
    NAV_TYPE = 235;
    LANDMARKS = 236;
    PAGE_LIST = 237;
    LANDMARK_TYPE = 238;
    NAV_CONTAINER_NAME = 239;
    REPRESENTATION = 241;
    LABEL = 244;
    TARGET_POSITION = 246;
    ENTRIES = 247;
    COVER_PAGE = 233;

    // position / location maps
    POSITION_MAP = 264;
    POSITION_ID_MAP = 265;
    LOCATION_MAP = 550;
    CONTAINS = 181;
    LOCATIONS = 182;
    PID = 184;
    EID = 185;
    RESOURCE_PATH = 395;

    // container-level
    NULL_SYM = 348;
    BC_RAW_MEDIA = 417;
    CONTAINER_ENTITY_MAP = 419;
    CONTAINER_LIST = 252;
    ENTITY_DEPENDENCIES = 253;
    MANDATORY_DEPENDENCIES = 254;
    BC_CONT_ID = 409;
    BC_COMPR_TYPE = 410;
    BC_DRM_SCHEME = 411;
    BC_CHUNK_SIZE = 412;
    BC_INDEX_TAB_OFFSET = 413;
    BC_INDEX_TAB_LENGTH = 414;
    BC_DOC_SYMBOL_OFFSET = 415;
    BC_DOC_SYMBOL_LENGTH = 416;
    BC_FCAPABILITIES_OFFSET = 594;
    BC_FCAPABILITIES_LENGTH = 595;
    FORMAT_CAPABILITIES = 593;
}

#[cfg(test)]
mod tests {
    use super::ALL;
    use std::collections::HashMap;

    /// Two identifiers for one SID is almost certainly a mistyped number.
    #[test]
    fn no_two_constants_share_a_sid() {
        let mut seen: HashMap<u32, &str> = HashMap::new();
        for &(ident, sid) in ALL {
            if let Some(prev) = seen.insert(sid, ident) {
                panic!("{prev} and {ident} are both declared as ${sid}");
            }
        }
    }
}
