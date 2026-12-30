//! Windows' per-app routing interface wants device ids in a longer form than the rest of
//! Core Audio uses. These helpers convert both ways.

use crate::model::Flow;

const PREFIX: &str = r"\\?\SWD#MMDEVAPI#";
const RENDER_SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
const CAPTURE_SUFFIX: &str = "#{2eef81be-33fa-4800-9670-1cd474972c3f}";

fn suffix(flow: Flow) -> &'static str {
    match flow {
        Flow::Output => RENDER_SUFFIX,
        Flow::Input => CAPTURE_SUFFIX,
    }
}

/// `{0.0.0.00000000}.{guid}` -> the form `SetPersistedDefaultAudioEndpoint` accepts.
pub fn to_policy_id(flow: Flow, device_id: &str) -> String {
    format!("{PREFIX}{device_id}{}", suffix(flow))
}

/// The reverse. `None` if the text is not in the long form for this flow.
pub fn from_policy_id(flow: Flow, policy_id: &str) -> Option<&str> {
    let rest = strip_prefix_ignore_case(policy_id, PREFIX)?;
    let cut = rest.len().checked_sub(suffix(flow).len())?;
    if !rest.is_char_boundary(cut) || !rest[cut..].eq_ignore_ascii_case(suffix(flow)) {
        return None;
    }
    Some(&rest[..cut])
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s.is_char_boundary(prefix.len()) {
        let (head, tail) = s.split_at(prefix.len());
        if head.eq_ignore_ascii_case(prefix) {
            return Some(tail);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "{0.0.0.00000000}.{8f4d1c2e-6a53-4b0f-9c1d-2f7b8a1e4d55}";

    #[test]
    fn round_trip() {
        for flow in [Flow::Output, Flow::Input] {
            let long = to_policy_id(flow, ID);
            assert_eq!(from_policy_id(flow, &long), Some(ID));
        }
    }

    #[test]
    fn exact_render_form() {
        assert_eq!(
            to_policy_id(Flow::Output, ID),
            r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{8f4d1c2e-6a53-4b0f-9c1d-2f7b8a1e4d55}#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
        );
    }

    #[test]
    fn rejects_other_shapes() {
        assert_eq!(from_policy_id(Flow::Output, ID), None);
        assert_eq!(from_policy_id(Flow::Output, ""), None);
        assert_eq!(
            from_policy_id(Flow::Input, &to_policy_id(Flow::Output, ID)),
            None
        );
        assert_eq!(from_policy_id(Flow::Output, "\\\\?\\SWD#MMDEVAPI#é"), None);
    }

    #[test]
    fn case_insensitive_like_windows() {
        let long = to_policy_id(Flow::Output, ID).to_uppercase();
        assert_eq!(
            from_policy_id(Flow::Output, &long),
            Some(ID.to_uppercase().as_str())
        );
    }
}
