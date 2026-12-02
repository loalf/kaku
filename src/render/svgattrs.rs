//! Attributes of imported SVG content (`svgAttrs`, `svgDefs`, svg-raw nodes).
//!
//! Penpot stores them under React prop names (`fillRule`, `clipPath`,
//! `xlinkHref`) in older files and as kebab-case (`fill-rule`, `view-box`) in
//! newer ones. Both are mapped back to the real SVG attribute names using the
//! same attribute list Penpot uses (`app.common.svg/svg-attrs` and
//! `svg-presentation-attrs`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::{Map, Value};

use crate::geom::fmt_num;
use crate::model::de::value_f64;
use crate::xml::El;

/// Attribute names whose spelling is not a plain lowercase word.
const NON_TRIVIAL_ATTRS: &[&str] = &[
    "accent-height",
    "alignment-baseline",
    "arabic-form",
    "attributeName",
    "attributeType",
    "baseFrequency",
    "baseline-shift",
    "baseProfile",
    "calcMode",
    "cap-height",
    "clip-path",
    "clip-rule",
    "clipPathUnits",
    "color-interpolation",
    "color-interpolation-filters",
    "color-profile",
    "color-rendering",
    "contentScriptType",
    "contentStyleType",
    "diffuseConstant",
    "dominant-baseline",
    "edgeMode",
    "enable-background",
    "externalResourcesRequired",
    "fill-opacity",
    "fill-rule",
    "filterRes",
    "filterUnits",
    "flood-color",
    "flood-opacity",
    "font-family",
    "font-size",
    "font-size-adjust",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-weight",
    "glyph-name",
    "glyph-orientation-horizontal",
    "glyph-orientation-vertical",
    "glyphRef",
    "gradientTransform",
    "gradientUnits",
    "horiz-adv-x",
    "horiz-origin-x",
    "horiz-origin-y",
    "image-rendering",
    "kernelMatrix",
    "kernelUnitLength",
    "keyPoints",
    "keySplines",
    "keyTimes",
    "lengthAdjust",
    "letter-spacing",
    "lighting-color",
    "limitingConeAngle",
    "marker-end",
    "marker-mid",
    "marker-start",
    "markerHeight",
    "markerUnits",
    "markerWidth",
    "mask-type",
    "maskContentUnits",
    "maskUnits",
    "numOctaves",
    "overline-position",
    "overline-thickness",
    "panose-1",
    "pathLength",
    "patternContentUnits",
    "patternTransform",
    "patternUnits",
    "pointer-events",
    "pointsAtX",
    "pointsAtY",
    "pointsAtZ",
    "preserveAlpha",
    "preserveAspectRatio",
    "primitiveUnits",
    "refX",
    "refY",
    "rendering-intent",
    "repeatCount",
    "repeatDur",
    "requiredExtensions",
    "requiredFeatures",
    "shape-rendering",
    "specularConstant",
    "specularExponent",
    "spreadMethod",
    "startOffset",
    "stdDeviation",
    "stitchTiles",
    "stop-color",
    "stop-opacity",
    "strikethrough-position",
    "strikethrough-thickness",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "surfaceScale",
    "systemLanguage",
    "tableValues",
    "targetX",
    "targetY",
    "text-anchor",
    "text-decoration",
    "text-rendering",
    "textLength",
    "underline-position",
    "underline-thickness",
    "unicode-bidi",
    "unicode-range",
    "units-per-em",
    "v-alphabetic",
    "v-hanging",
    "v-ideographic",
    "v-mathematical",
    "vert-adv-y",
    "vert-origin-x",
    "vert-origin-y",
    "viewBox",
    "viewTarget",
    "word-spacing",
    "writing-mode",
    "x-height",
    "xChannelSelector",
    "xlink:actuate",
    "xlink:arcrole",
    "xlink:href",
    "xlink:role",
    "xlink:show",
    "xlink:title",
    "xlink:type",
    "xml:base",
    "xml:lang",
    "xml:space",
    "xmlns:xlink",
    "yChannelSelector",
    "zoomAndPan",
];

fn camelize(s: &str) -> String {
    let s = s.replacen(':', "-", 1);
    let mut out = String::with_capacity(s.len());
    let mut up = false;
    for c in s.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn kebab(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn table() -> &'static HashMap<String, &'static str> {
    static T: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m = HashMap::new();
        for &a in NON_TRIVIAL_ATTRS {
            let camel = camelize(a);
            m.insert(kebab(&camel), a);
            m.insert(camel, a);
            m.insert(a.to_string(), a);
        }
        m.insert("className".into(), "class");
        m.insert("class-name".into(), "class");
        m
    })
}

/// Map a stored attribute key to the SVG attribute name. `None` drops it.
pub fn attr_name(key: &str) -> Option<String> {
    if key.is_empty() || key == "xmlnsXlink" || key == "xmlns-xlink" || key == "xmlns:xlink" {
        return None;
    }
    if key == "href" {
        return Some("href".into());
    }
    if let Some(n) = table().get(key) {
        return Some((*n).to_string());
    }
    if key.chars().any(|c| c.is_ascii_uppercase()) {
        return Some(kebab(key));
    }
    Some(key.to_string())
}

/// CSS property name for a stored style key (`fillOpacity` -> `fill-opacity`).
pub fn css_name(key: &str) -> String {
    if key.contains('-') {
        return key.to_string();
    }
    let k = kebab(key);
    if k.starts_with("webkit-") || k.starts_with("moz-") || k.starts_with("ms-") {
        format!("-{k}")
    } else {
        k
    }
}

pub fn value_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) => value_f64(v).map(fmt_num),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Parse an inline `style` attribute string into declarations.
pub fn parse_style(s: &str) -> Vec<(String, String)> {
    s.split(';')
        .filter_map(|decl| {
            let (k, v) = decl.split_once(':')?;
            let (k, v) = (k.trim(), v.trim());
            if k.is_empty() || v.is_empty() {
                None
            } else {
                Some((k.to_string(), v.to_string()))
            }
        })
        .collect()
}

/// Style declarations stored either as a map or a CSS string.
pub fn style_decls(v: &Value) -> Vec<(String, String)> {
    match v {
        Value::Object(m) => m
            .iter()
            .filter_map(|(k, v)| Some((css_name(k), value_str(v)?)))
            .collect(),
        Value::String(s) => parse_style(s),
        _ => vec![],
    }
}

/// Apply stored attributes to an element. `map_id` rewrites `url(#id)`,
/// `#id` references and `id` values.
pub fn apply_attrs(el: &mut El, attrs: &Map<String, Value>, map_id: &dyn Fn(&str) -> String) {
    for (k, v) in attrs {
        if k == "style" {
            for (sk, sv) in style_decls(v) {
                el.set_style(&sk, rewrite_refs(&sv, map_id));
            }
            continue;
        }
        let Some(name) = attr_name(k) else { continue };
        let Some(val) = value_str(v) else { continue };
        let val = if name == "id" {
            map_id(&val)
        } else {
            rewrite_refs(&val, map_id)
        };
        el.set(&name, val);
    }
}

/// Rewrite `url(#id)` and leading `#id` references through `map_id`.
pub fn rewrite_refs(val: &str, map_id: &dyn Fn(&str) -> String) -> String {
    if let Some(id) = val.strip_prefix('#')
        && !id.contains(' ')
        && !id.contains(')')
    {
        return format!("#{}", map_id(id));
    }
    if !val.contains("url(") {
        return val.to_string();
    }
    let mut out = String::new();
    let mut rest = val;
    while let Some(pos) = rest.find("url(") {
        out.push_str(&rest[..pos + 4]);
        rest = &rest[pos + 4..];
        let Some(end) = rest.find(')') else { break };
        let inner = rest[..end].trim().trim_matches(|c| c == '\'' || c == '"');
        if let Some(id) = inner.strip_prefix('#') {
            out.push('#');
            out.push_str(&map_id(id));
        } else {
            out.push_str(inner);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(attr_name("fillRule").as_deref(), Some("fill-rule"));
        assert_eq!(attr_name("fill-rule").as_deref(), Some("fill-rule"));
        assert_eq!(attr_name("viewBox").as_deref(), Some("viewBox"));
        assert_eq!(attr_name("view-box").as_deref(), Some("viewBox"));
        assert_eq!(attr_name("xlinkHref").as_deref(), Some("xlink:href"));
        assert_eq!(attr_name("clipPath").as_deref(), Some("clip-path"));
        assert_eq!(attr_name("clipPathUnits").as_deref(), Some("clipPathUnits"));
        assert_eq!(
            attr_name("colorInterpolationFilters").as_deref(),
            Some("color-interpolation-filters")
        );
        assert_eq!(attr_name("stdDeviation").as_deref(), Some("stdDeviation"));
        assert_eq!(attr_name("className").as_deref(), Some("class"));
        assert_eq!(attr_name("xmlnsXlink"), None);
    }

    #[test]
    fn refs() {
        let f = |id: &str| format!("p-{id}");
        assert_eq!(rewrite_refs("url(#a)", &f), "url(#p-a)");
        assert_eq!(rewrite_refs("url('#a') x", &f), "url(#p-a) x");
        assert_eq!(rewrite_refs("#b", &f), "#p-b");
        assert_eq!(rewrite_refs("red", &f), "red");
    }
}
