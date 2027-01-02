const MAX_PARAMS: usize = 32;
const MAX_INTERMEDIATES: usize = 2;
const MAX_OSC_PARAMS: usize = 16;
const MAX_OSC_LENGTH: usize = 8 * 1024 * 1024;
const RETAINED_OSC_CAPACITY: usize = 64 * 1024;
const MAX_DCS_REQUEST_LENGTH: usize = 1024;

pub trait Perform {
    fn print_ascii(&mut self, text: &[u8]);
    fn print(&mut self, character: char);
    fn execute(&mut self, byte: u8);
    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignoring: bool, action: u8);
    fn esc_dispatch(&mut self, intermediates: &[u8], byte: u8);
    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool);
    // DECRQSS (`$`) and XTGETTCAP (`+`), the device control strings that ask something.
    fn dcs_request(&mut self, intermediate: u8, data: &[u8]);
}

#[derive(Default)]
pub struct Params {
    subparams: [u8; MAX_PARAMS],
    values: [u16; MAX_PARAMS],
    current_subparams: u8,
    len: usize,
}

impl Params {
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn is_full(&self) -> bool {
        self.len == MAX_PARAMS
    }

    fn clear(&mut self) {
        self.current_subparams = 0;
        self.len = 0;
    }

    fn push(&mut self, value: u16) {
        self.subparams[self.len - self.current_subparams as usize] = self.current_subparams + 1;
        self.values[self.len] = value;
        self.current_subparams = 0;
        self.len += 1;
    }

    fn extend(&mut self, value: u16) {
        self.subparams[self.len - self.current_subparams as usize] = self.current_subparams + 1;
        self.values[self.len] = value;
        self.current_subparams += 1;
        self.len += 1;
    }

    pub fn iter(&self) -> ParamsIter<'_> {
        ParamsIter { params: self, index: 0 }
    }
}

pub struct ParamsIter<'a> {
    params: &'a Params,
    index: usize,
}

impl<'a> Iterator for ParamsIter<'a> {
    type Item = &'a [u16];

    fn next(&mut self) -> Option<Self::Item> {
        if self.index >= self.params.len {
            return None;
        }
        let count = self.params.subparams[self.index] as usize;
        let param = &self.params.values[self.index..self.index + count];
        self.index += count;
        Some(param)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    DcsEntry,
    DcsParam,
    DcsIntermediate,
    DcsPassthrough,
    DcsIgnore,
    OscString,
    SosPmApcString,
}

#[derive(Default)]
pub struct Parser {
    state: State,
    params: Params,
    param: u16,
    intermediates: [u8; MAX_INTERMEDIATES],
    intermediate_count: usize,
    ignoring: bool,
    osc_raw: Vec<u8>,
    osc_params: [(usize, usize); MAX_OSC_PARAMS],
    osc_param_count: usize,
    osc_overflow: bool,
    dcs_request: Option<u8>,
    dcs_raw: Vec<u8>,
    partial_utf8: [u8; 4],
    partial_utf8_len: usize,
}

fn printable_ascii_prefix(bytes: &[u8]) -> usize {
    const LOW: u64 = 0x2020_2020_2020_2020;
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let mut index = 0;
    while let Some(chunk) = bytes.get(index..index + 8) {
        let word = u64::from_le_bytes(chunk.try_into().unwrap_or([0; 8]));
        let below_space = word.wrapping_sub(LOW) & !word & HIGH;
        let delete_or_above = (word.wrapping_add(ONES) | word) & HIGH;
        let stops = below_space | delete_or_above;
        if stops != 0 {
            return index + (stops.trailing_zeros() / 8) as usize;
        }
        index += 8;
    }
    while index < bytes.len() && (0x20..0x7f).contains(&bytes[index]) {
        index += 1;
    }
    index
}

fn decode_utf8(bytes: &[u8]) -> Option<(char, usize)> {
    let continuation = |index: usize| bytes.get(index).filter(|&&byte| byte & 0xc0 == 0x80).map(|&byte| (byte & 0x3f) as u32);
    let first = bytes[0] as u32;
    let (code, length, minimum) = match first {
        0xc2..=0xdf => ((first & 0x1f) << 6 | continuation(1)?, 2, 0xa0),
        0xe0..=0xef => ((first & 0x0f) << 12 | continuation(1)? << 6 | continuation(2)?, 3, 0x800),
        0xf0..=0xf4 => ((first & 0x07) << 18 | continuation(1)? << 12 | continuation(2)? << 6 | continuation(3)?, 4, 0x10000),
        _ => return None,
    };
    if code < minimum {
        return None;
    }
    char::from_u32(code).map(|character| (character, length))
}

fn dispatch_text<P: Perform>(performer: &mut P, text: &str) {
    for character in text.chars() {
        match character {
            '\u{80}'..='\u{9f}' => performer.execute(character as u8),
            _ => performer.print(character),
        }
    }
}

impl Parser {
    pub fn advance<P: Perform>(&mut self, performer: &mut P, bytes: &[u8]) {
        let mut index = 0;
        if self.partial_utf8_len != 0 {
            index += self.advance_partial_utf8(performer, bytes);
        }
        while index < bytes.len() {
            match self.state {
                State::Ground => index += self.advance_ground(performer, &bytes[index..]),
                State::CsiEntry | State::CsiParam => {
                    let consumed = self.advance_csi_params(performer, &bytes[index..]);
                    if consumed == 0 {
                        self.change_state(performer, bytes[index]);
                        index += 1;
                    } else {
                        index += consumed;
                    }
                }
                _ => {
                    self.change_state(performer, bytes[index]);
                    index += 1;
                }
            }
        }
    }

    fn advance_csi_params<P: Perform>(&mut self, performer: &mut P, bytes: &[u8]) -> usize {
        let mut index = 0;
        while let Some(&byte) = bytes.get(index) {
            match byte {
                b'0'..=b'9' => self.param_digit(byte),
                b';' => self.next_param(),
                b':' => self.subparam(),
                0x40..=0x7e => {
                    self.csi_dispatch(performer, byte);
                    return index + 1;
                }
                _ => return index,
            }
            self.state = State::CsiParam;
            index += 1;
        }
        index
    }

    fn advance_ground<P: Perform>(&mut self, performer: &mut P, bytes: &[u8]) -> usize {
        let mut index = 0;
        while index < bytes.len() {
            let run = printable_ascii_prefix(&bytes[index..]);
            if run > 0 {
                performer.print_ascii(&bytes[index..index + run]);
                index += run;
                continue;
            }
            let byte = bytes[index];
            if byte == 0x1b {
                self.reset_params();
                if bytes.get(index + 1) == Some(&b'[') {
                    self.state = State::CsiEntry;
                    index += 2;
                    index += self.advance_csi_params(performer, &bytes[index..]);
                    if self.state == State::Ground {
                        continue;
                    }
                    return index;
                }
                self.state = State::Escape;
                return index + 1;
            }
            if byte < 0x80 {
                if byte == 0x7f {
                    performer.print('\x7f');
                } else {
                    performer.execute(byte);
                }
                index += 1;
                continue;
            }
            if let Some((character, length)) = decode_utf8(&bytes[index..]) {
                performer.print(character);
                index += length;
                continue;
            }
            let end = bytes[index..].iter().position(|&byte| byte < 0x80).map_or(bytes.len(), |offset| index + offset);
            match std::str::from_utf8(&bytes[index..end]) {
                Ok(text) => {
                    dispatch_text(performer, text);
                    index = end;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if let Ok(text) = std::str::from_utf8(&bytes[index..index + valid]) {
                        dispatch_text(performer, text);
                    }
                    index += valid;
                    match error.error_len() {
                        Some(length) => {
                            if length == 1 && bytes[index] <= 0x9f {
                                performer.execute(bytes[index]);
                            } else {
                                performer.print('\u{fffd}');
                            }
                            index += length;
                        }
                        None if end < bytes.len() => {
                            performer.print('\u{fffd}');
                            index = end;
                        }
                        None => {
                            let remaining = &bytes[index..end];
                            self.partial_utf8[..remaining.len()].copy_from_slice(remaining);
                            self.partial_utf8_len = remaining.len();
                            return bytes.len();
                        }
                    }
                }
            }
        }
        index
    }

    fn advance_partial_utf8<P: Perform>(&mut self, performer: &mut P, bytes: &[u8]) -> usize {
        let old = self.partial_utf8_len;
        let copied = bytes.len().min(self.partial_utf8.len() - old);
        self.partial_utf8[old..old + copied].copy_from_slice(&bytes[..copied]);
        self.partial_utf8_len += copied;
        match std::str::from_utf8(&self.partial_utf8[..self.partial_utf8_len]) {
            Ok(text) => {
                let character = text.chars().next().unwrap_or('\u{fffd}');
                performer.print(character);
                self.partial_utf8_len = 0;
                character.len_utf8() - old
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if valid > 0 {
                    let character =
                        std::str::from_utf8(&self.partial_utf8[..valid]).ok().and_then(|text| text.chars().next()).unwrap_or('\u{fffd}');
                    performer.print(character);
                    self.partial_utf8_len = 0;
                    return character.len_utf8() - old;
                }
                match error.error_len() {
                    Some(length) => {
                        performer.print('\u{fffd}');
                        self.partial_utf8_len = 0;
                        length - old
                    }
                    None => copied,
                }
            }
        }
    }

    fn change_state<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match self.state {
            State::Ground => {}
            State::Escape => self.advance_escape(performer, byte),
            State::EscapeIntermediate => self.advance_escape_intermediate(performer, byte),
            State::CsiEntry => self.advance_csi_entry(performer, byte),
            State::CsiParam => self.advance_csi_param(performer, byte),
            State::CsiIntermediate => self.advance_csi_intermediate(performer, byte),
            State::CsiIgnore => self.advance_csi_ignore(performer, byte),
            State::DcsEntry => self.advance_dcs_entry(performer, byte),
            State::DcsParam => self.advance_dcs_param(performer, byte),
            State::DcsIntermediate => self.advance_dcs_intermediate(performer, byte),
            State::DcsPassthrough => self.advance_dcs_passthrough(performer, byte),
            State::DcsIgnore | State::SosPmApcString => self.anywhere(performer, byte),
            State::OscString => self.advance_osc_string(performer, byte),
        }
    }

    fn advance_escape<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f => performer.execute(byte),
            0x20..=0x2f => {
                self.collect(byte);
                self.state = State::EscapeIntermediate;
            }
            0x50 => {
                self.reset_params();
                self.state = State::DcsEntry;
            }
            0x58 | 0x5e | 0x5f => self.state = State::SosPmApcString,
            0x5b => {
                self.reset_params();
                self.state = State::CsiEntry;
            }
            0x5d => {
                self.osc_raw.clear();
                self.osc_param_count = 0;
                self.osc_overflow = false;
                self.state = State::OscString;
            }
            0x30..=0x7e => {
                performer.esc_dispatch(&self.intermediates[..self.intermediate_count], byte);
                self.state = State::Ground;
            }
            0x18 | 0x1a => {
                performer.execute(byte);
                self.state = State::Ground;
            }
            _ => {}
        }
    }

    fn advance_escape_intermediate<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f => performer.execute(byte),
            0x20..=0x2f => self.collect(byte),
            0x30..=0x7e => {
                performer.esc_dispatch(&self.intermediates[..self.intermediate_count], byte);
                self.state = State::Ground;
            }
            0x7f => {}
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_csi_entry<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f => performer.execute(byte),
            0x20..=0x2f => {
                self.collect(byte);
                self.state = State::CsiIntermediate;
            }
            0x30..=0x39 => {
                self.param_digit(byte);
                self.state = State::CsiParam;
            }
            0x3a => {
                self.subparam();
                self.state = State::CsiParam;
            }
            0x3b => {
                self.next_param();
                self.state = State::CsiParam;
            }
            0x3c..=0x3f => {
                self.collect(byte);
                self.state = State::CsiParam;
            }
            0x40..=0x7e => self.csi_dispatch(performer, byte),
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_csi_param<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f => performer.execute(byte),
            0x20..=0x2f => {
                self.collect(byte);
                self.state = State::CsiIntermediate;
            }
            0x30..=0x39 => self.param_digit(byte),
            0x3a => self.subparam(),
            0x3b => self.next_param(),
            0x3c..=0x3f => self.state = State::CsiIgnore,
            0x40..=0x7e => self.csi_dispatch(performer, byte),
            0x7f => {}
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_csi_intermediate<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f => performer.execute(byte),
            0x20..=0x2f => self.collect(byte),
            0x30..=0x3f => self.state = State::CsiIgnore,
            0x40..=0x7e => self.csi_dispatch(performer, byte),
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_csi_ignore<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f => performer.execute(byte),
            0x20..=0x3f | 0x7f => {}
            0x40..=0x7e => self.state = State::Ground,
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_dcs_entry<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f | 0x7f => {}
            0x20..=0x2f => {
                self.collect(byte);
                self.state = State::DcsIntermediate;
            }
            0x30..=0x39 => {
                self.param_digit(byte);
                self.state = State::DcsParam;
            }
            0x3a => {
                self.subparam();
                self.state = State::DcsParam;
            }
            0x3b => {
                self.next_param();
                self.state = State::DcsParam;
            }
            0x3c..=0x3f => {
                self.collect(byte);
                self.state = State::DcsParam;
            }
            0x40..=0x7e => self.start_dcs(byte),
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_dcs_param<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f | 0x7f => {}
            0x20..=0x2f => {
                self.collect(byte);
                self.state = State::DcsIntermediate;
            }
            0x30..=0x39 => self.param_digit(byte),
            0x3a => self.subparam(),
            0x3b => self.next_param(),
            0x3c..=0x3f => self.state = State::DcsIgnore,
            0x40..=0x7e => self.start_dcs(byte),
            _ => self.anywhere(performer, byte),
        }
    }

    fn advance_dcs_intermediate<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x17 | 0x19 | 0x1c..=0x1f | 0x7f => {}
            0x20..=0x2f => self.collect(byte),
            0x30..=0x3f => self.state = State::DcsIgnore,
            0x40..=0x7e => self.start_dcs(byte),
            _ => self.anywhere(performer, byte),
        }
    }

    fn start_dcs(&mut self, action: u8) {
        let intermediate = self.intermediates[0];
        let asks = action == b'q' && self.intermediate_count == 1 && matches!(intermediate, b'$' | b'+');
        self.dcs_request = asks.then_some(intermediate);
        self.dcs_raw.clear();
        self.state = State::DcsPassthrough;
    }

    fn advance_dcs_passthrough<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x18 | 0x1a => {
                performer.execute(byte);
                self.dcs_request = None;
                self.state = State::Ground;
            }
            0x1b => {
                if let Some(intermediate) = self.dcs_request.take().filter(|_| self.dcs_raw.len() <= MAX_DCS_REQUEST_LENGTH) {
                    performer.dcs_request(intermediate, &self.dcs_raw);
                }
                self.reset_params();
                self.state = State::Escape;
            }
            _ if self.dcs_request.is_some() && self.dcs_raw.len() <= MAX_DCS_REQUEST_LENGTH => self.dcs_raw.push(byte),
            _ => {}
        }
    }

    fn advance_osc_string<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x00..=0x06 | 0x08..=0x17 | 0x19 | 0x1c..=0x1f => {}
            0x07 => {
                self.osc_end(performer, byte);
                self.state = State::Ground;
            }
            0x18 | 0x1a => {
                self.osc_end(performer, byte);
                performer.execute(byte);
                self.state = State::Ground;
            }
            0x1b => {
                self.osc_end(performer, byte);
                self.reset_params();
                self.state = State::Escape;
            }
            0x3b if self.osc_param_count + 1 < MAX_OSC_PARAMS => self.osc_put_param(),
            _ if self.osc_raw.len() < MAX_OSC_LENGTH => self.osc_raw.push(byte),
            _ => self.osc_overflow = true,
        }
    }

    fn anywhere<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        match byte {
            0x18 | 0x1a => {
                performer.execute(byte);
                self.state = State::Ground;
            }
            0x1b => {
                self.reset_params();
                self.state = State::Escape;
            }
            _ => {}
        }
    }

    fn csi_dispatch<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        if self.params.is_full() {
            self.ignoring = true;
        } else {
            self.params.push(self.param);
        }
        performer.csi_dispatch(&self.params, &self.intermediates[..self.intermediate_count], self.ignoring, byte);
        self.state = State::Ground;
    }

    fn collect(&mut self, byte: u8) {
        if self.intermediate_count == MAX_INTERMEDIATES {
            self.ignoring = true;
        } else {
            self.intermediates[self.intermediate_count] = byte;
            self.intermediate_count += 1;
        }
    }

    fn subparam(&mut self) {
        if self.params.is_full() {
            self.ignoring = true;
        } else {
            self.params.extend(self.param);
            self.param = 0;
        }
    }

    fn next_param(&mut self) {
        if self.params.is_full() {
            self.ignoring = true;
        } else {
            self.params.push(self.param);
            self.param = 0;
        }
    }

    fn param_digit(&mut self, byte: u8) {
        self.param = self.param.saturating_mul(10).saturating_add((byte - b'0') as u16);
    }

    fn osc_put_param(&mut self) {
        let end = self.osc_raw.len();
        match self.osc_param_count {
            0 => self.osc_params[0] = (0, end),
            count => self.osc_params[count] = (self.osc_params[count - 1].1, end),
        }
        self.osc_param_count += 1;
    }

    fn osc_end<P: Perform>(&mut self, performer: &mut P, byte: u8) {
        if !self.osc_overflow {
            self.osc_put_param();
            let mut params: [&[u8]; MAX_OSC_PARAMS] = [&[]; MAX_OSC_PARAMS];
            for (slot, &(start, end)) in params.iter_mut().zip(&self.osc_params[..self.osc_param_count]) {
                *slot = &self.osc_raw[start..end];
            }
            performer.osc_dispatch(&params[..self.osc_param_count], byte == 0x07);
        }
        self.osc_raw.clear();
        self.osc_raw.shrink_to(RETAINED_OSC_CAPACITY);
        self.osc_param_count = 0;
        self.osc_overflow = false;
    }

    fn reset_params(&mut self) {
        self.intermediate_count = 0;
        self.ignoring = false;
        self.param = 0;
        self.params.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        text: String,
        osc: Vec<Vec<Vec<u8>>>,
        dcs: Vec<(u8, Vec<u8>)>,
    }

    impl Perform for Recorder {
        fn print_ascii(&mut self, text: &[u8]) {
            self.text.extend(text.iter().map(|&byte| byte as char));
        }

        fn print(&mut self, character: char) {
            self.text.push(character);
        }

        fn execute(&mut self, _: u8) {}

        fn csi_dispatch(&mut self, _: &Params, _: &[u8], _: bool, _: u8) {}

        fn esc_dispatch(&mut self, _: &[u8], _: u8) {}

        fn osc_dispatch(&mut self, params: &[&[u8]], _: bool) {
            self.osc.push(params.iter().map(|param| param.to_vec()).collect());
        }

        fn dcs_request(&mut self, intermediate: u8, data: &[u8]) {
            self.dcs.push((intermediate, data.to_vec()));
        }
    }

    #[test]
    fn only_short_device_control_requests_are_dispatched() {
        let (_, recorder) = feed(&[b"\x1bP$", b"q", b"m\x1b\\a\x1bP+q544e;436f\x1b\\b"]);
        assert_eq!(recorder.dcs, [(b'$', b"m".to_vec()), (b'+', b"544e;436f".to_vec())]);
        assert_eq!(recorder.text, "ab");
        let long = [b"\x1bP+q".to_vec(), b"4".repeat(MAX_DCS_REQUEST_LENGTH + 1), b"\x1b\\".to_vec()].concat();
        let (_, recorder) = feed(&[b"\x1bPq#0sixel\x1b\\\x1bP1$tx\x1b\\\x1bP$qm\x18\x1bP$$qm\x1b\\", &long, b"c"]);
        assert!(recorder.dcs.is_empty() && recorder.text == "c", "{:?}", recorder.dcs);
    }

    fn feed(chunks: &[&[u8]]) -> (Parser, Recorder) {
        let mut parser = Parser::default();
        let mut recorder = Recorder::default();
        for chunk in chunks {
            parser.advance(&mut recorder, chunk);
        }
        (parser, recorder)
    }

    #[test]
    fn utf8_split_across_reads_keeps_every_character() {
        let text = "ñoñ日本🙂x\u{301}é";
        let bytes = text.as_bytes();
        for first in 0..=bytes.len() {
            for second in first..=bytes.len() {
                let (_, recorder) = feed(&[&bytes[..first], &bytes[first..second], &bytes[second..]]);
                assert_eq!(recorder.text, text, "split at {first} and {second}");
            }
        }
        assert_eq!(feed(&[b"\xc3", b"\xb1o\xc3\xb1"]).1.text, "ñoñ");
    }

    #[test]
    fn an_unterminated_osc_string_stops_growing_and_is_dropped() {
        let filler = vec![b'a'; MAX_OSC_LENGTH + 1024];
        let (parser, recorder) = feed(&[b"\x1b]0;", &filler, b"\x07\x1b]0;ok\x07"]);
        assert_eq!(recorder.osc, [vec![b"0".to_vec(), b"ok".to_vec()]]);
        assert!(parser.osc_raw.capacity() <= RETAINED_OSC_CAPACITY);
    }

    #[test]
    fn osc_parameters_past_the_limit_are_kept_in_the_last_one() {
        let (_, recorder) = feed(&[b"\x1b]8;;", "a;".repeat(20).as_bytes(), b"\x07"]);
        let params = &recorder.osc[0];
        assert_eq!(params.len(), MAX_OSC_PARAMS);
        let rest = "a;".repeat(20 - (MAX_OSC_PARAMS - 3));
        assert_eq!(params[MAX_OSC_PARAMS - 1], rest.as_bytes());
    }

    #[test]
    fn a_c1_string_terminator_byte_inside_utf8_does_not_end_a_dcs_string() {
        let (_, recorder) = feed(&["\x1bPtmux;“quoted”\x1b\\after".as_bytes()]);
        assert_eq!(recorder.text, "after");
    }
}
