//! Tests of the compiler. `build` and `FakeRes` serve the other modules'
//! tests too, as `crate::kaku::tests_support`.

use super::*;
use crate::kaku::parse;

/// Monospace-ish metrics: every character is half the font size wide.
pub struct FakeRes;
impl Resources for FakeRes {
    fn image_data_uri(&self, _: &str) -> Option<String> {
        None
    }
    fn font_family(&self, family: &str, _: &str, _: &str) -> String {
        family.to_string()
    }
    fn measure_text(&self, _: &str, _: &str, _: &str, size: f64, text: &str) -> f64 {
        size * 0.5 * text.chars().count() as f64
    }
    fn font_metrics(&self, _: &str, _: &str, _: &str) -> (f64, f64) {
        (0.8, 0.2)
    }
}

pub fn build(src: &str) -> Result<Built, Vec<Diag>> {
    let doc = parse(src)?;
    compile(
        &doc,
        &Ctx {
            base_dir: Path::new("."),
            name: "test",
            res: &FakeRes,
            themes: &[],
        },
    )
}

fn shape(b: &Built, name: &str) -> Value {
    b.pages[0]
        .shapes()
        .into_iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("no shape {name}"))
}

#[test]
fn board_relative_coordinates_mirror_and_repeat() {
    let b = build(
        "palette metal=#3B3B45\nboard Pot 400x400 100,50\n  group G\n    rect Handle 52,196 50x20 metal r=1,2,3,4 mirror=center\n  path S \"M10,10 L20,20\" stroke=#000/2 repeat=3,40,0\n",
    )
    .unwrap();
    let h = &shape(&b, "Handle");
    assert_eq!(h["x"], 152.0);
    assert_eq!(h["y"], 246.0);
    let m = &shape(&b, "Handle (mirrored)");
    assert_eq!(m["x"], 100.0 + 400.0 - 52.0 - 50.0);
    assert_eq!((m["r1"].clone(), m["r2"].clone()), (json!(2.0), json!(1.0)));
    let g = &shape(&b, "G");
    assert_eq!(g["selrect"]["x1"], 152.0);
    assert_eq!(g["selrect"]["x2"], 100.0 + 400.0 - 52.0);
    assert_eq!(shape(&b, "S 3")["content"], "M190,60L200,70");
    // Parent links: the handle's parent is the group, its frame the board.
    let board = &shape(&b, "Pot");
    assert_eq!(h["parentId"], g["id"]);
    assert_eq!(h["frameId"], board["id"]);
    assert_eq!(board["parentId"], ROOT_ID);
}

#[test]
fn bare_size_numbers_and_mixed_fonts_are_explained() {
    let Err(e) = build("board B 300x100\n  text T 10,10 150 \"Hi\"\n") else {
        panic!()
    };
    assert!(e[0].msg.contains("use w=150 to wrap"), "{}", e[0].msg);
    let Err(e) = build("board B 300x100\n  rect R 10,10 50 #000\n") else {
        panic!()
    };
    assert!(e[0].msg.contains("write it as 50xH"), "{}", e[0].msg);

    let b = build("style s font=Inter\nboard B 300x100\n  text A 10,10 \"A\" font=Inter\n  text B 10,40 \"B\"\n  text C 10,70 \"C\" style=s\n").unwrap();
    let w: Vec<_> = b
        .notes
        .iter()
        .filter(|d| d.msg.contains("no font is set"))
        .collect();
    assert_eq!(w.len(), 1);
    assert_eq!(
        (w[0].line, w[0].level),
        (Some(4), crate::diag::Level::Warning)
    );
    // All texts on the default font: nothing to say.
    let b = build("board B 300x100\n  text A 10,10 \"A\"\n  text B 10,40 \"B\"\n").unwrap();
    assert!(b.notes.is_empty());

    // A literal equal to a token is only worth linking when the token
    // has that value in every theme.
    let src = "tokens Core\n  color color red=#D02425\ntokens Light\n  color color ink=#111111\ntokens Dark\n  color color ink=#EEEEEE\ntheme Light sets=Core,Light\ntheme Dark sets=Core,Dark\nboard B 100x100\n  rect R 10,10 20x20 #111111\n  rect S 40,10 20x20 #D02425\n";
    let b = build(src).unwrap();
    let hints: Vec<&str> = b.notes.iter().map(|d| d.msg.as_str()).collect();
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert!(hints[0].contains("{color.red}"));
    // A token name written without braces.
    let Err(e) = build(
        "tokens Core\n  color color bottle=#4C8C6B\nboard B 100x100\n  rect R 10,10 20x20 bottle\n",
    ) else {
        panic!()
    };
    assert!(
        e[0].msg.contains("to use the token, write {color.bottle}"),
        "{}",
        e[0].msg
    );
}

#[test]
fn rotation_sets_transform_and_points() {
    let b = build("board B 100x100\n  rect R 40,40 20x10 #000 rotate=90\n").unwrap();
    let r = &shape(&b, "R");
    assert_eq!(r["rotation"], 90.0);
    assert!((r["transform"]["b"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    // Rotated 90° about its centre (50,45): the top-left corner lands at (55,35).
    let p0 = &r["points"][0];
    assert!((p0["x"].as_f64().unwrap() - 55.0).abs() < 1e-9);
    assert!((p0["y"].as_f64().unwrap() - 35.0).abs() < 1e-9);
}

#[test]
fn text_sizes_itself() {
    let b = build("board B 300x100\n  text T 10,10 \"Hello\" size=20 lh=1.5\n  text W 10,50 w=40 \"aaaa bbbb\" size=10\n").unwrap();
    let t = &shape(&b, "T");
    assert_eq!(t["growType"], "auto-width");
    assert_eq!(t["width"], 50.0);
    assert_eq!(t["height"], 30.0);
    let w = &shape(&b, "W");
    assert_eq!(w["growType"], "auto-height");
    assert_eq!(w["height"], 24.0); // two lines of 10 * 1.2
    let leaf = &t["content"]["children"][0]["children"][0]["children"][0];
    assert_eq!(leaf["text"], "Hello");
    assert_eq!(leaf["fontId"], "sourcesanspro");
}

#[test]
fn a_text_measured_again_at_another_width_wraps_anew() {
    let text = "\"aaaa bbbb\" size=10";
    let b = build(&format!(
        "board B 300x100\n  text A 10,10 w=40 {text}\n  text C 10,40 w=200 {text}\n  text D 10,70 w=40 {text}\n"
    ))
    .unwrap();
    assert_eq!(shape(&b, "A")["height"], 24.0); // two lines of 10 * 1.2
    assert_eq!(shape(&b, "C")["height"], 12.0);
    assert_eq!(shape(&b, "D")["height"], 24.0);
}

#[test]
fn styles_palette_and_gradients() {
    let b = build(
        "palette a=#112233@0.5\nstyle s a stroke=#fff/2\nboard B 10x10\n  rect R 0,0 5x5 style=s\n  rect G 0,0 5x5 linear(#000,#fff,90)\n",
    )
    .unwrap();
    let r = &shape(&b, "R");
    assert_eq!(r["fills"][0]["fillColor"], "#112233");
    assert_eq!(r["fills"][0]["fillOpacity"], 0.5);
    assert_eq!(r["strokes"][0]["strokeAlignment"], "inner");
    let g = &shape(&b, "G")["fills"][0]["fillColorGradient"];
    assert!((g["startX"].as_f64().unwrap() - 0.0).abs() < 1e-9);
    assert!((g["endX"].as_f64().unwrap() - 1.0).abs() < 1e-9);
}

#[test]
fn errors_point_at_lines() {
    let errs = build("board B 10x10\n  rect R 0,0 5x5 nope\n  ellipse E 0,0 5x5 r=3\n")
        .err()
        .unwrap();
    let lines: Vec<usize> = errs.iter().filter_map(|e| e.line).collect();
    assert_eq!(lines, vec![2, 3]);
}

#[test]
fn components_mains_copies_and_overrides() {
    let src = "palette red=#D02425\nstyle label size=14 weight=700 font=Montserrat white align=center valign=center\n\
component Button 120x40 red r=20\n  text Label 0,0 120x40 \"Zum Casino\" style=label\n\
component Card 300x100 #FFFFFF\n  text Title 16,16 \"Name\" size=18\n  use Button 160,30\n\
board Page 800x400\n  use Card 20,20 Title=\"SlotLords\" Label=\"Zum Bonus\"\n  use Button 20,200 Label.color=#000000 repeat=2,140,0\n";
    let b = build(src).unwrap();
    let shapes = &b.pages[0].shapes();
    let by_id = |id: &Value| shapes.iter().find(|s| &s["id"] == id).unwrap();
    // Two components, each with a main.
    assert_eq!(b.components.len(), 2);
    let card_comp = b.components.iter().find(|c| c["name"] == "Card").unwrap();
    let card_main = by_id(&card_comp["mainInstanceId"]);
    assert_eq!(card_main["mainInstance"], true);
    assert_eq!(card_main["componentRoot"], true);
    assert!(card_main.get("shapeRef").is_none());
    // The Button inside Card's main is a nested copy of Button's main.
    let nested = by_id(&card_main["shapes"][1]);
    assert_eq!(
        nested["componentId"],
        b.components.iter().find(|c| c["name"] == "Button").unwrap()["id"]
    );
    assert!(nested.get("componentRoot").is_none());
    let button_main =
        by_id(&b.components.iter().find(|c| c["name"] == "Button").unwrap()["mainInstanceId"]);
    assert_eq!(nested["shapeRef"], button_main["id"]);
    // A copy of Card on the page: root copy pointing at Card's main.
    let copy = shapes
        .iter()
        .find(|s| s["name"] == "Card" && s.get("mainInstance").is_none())
        .unwrap();
    assert_eq!(copy["componentRoot"], true);
    assert_eq!(copy["shapeRef"], card_main["id"]);
    let page = shapes.iter().find(|s| s["name"] == "Page").unwrap();
    assert_eq!(
        copy["x"].as_f64().unwrap(),
        page["x"].as_f64().unwrap() + 20.0
    );
    let title = by_id(&copy["shapes"][0]);
    assert_eq!(title["shapeRef"], card_main["shapes"][0]);
    assert_eq!(title["touched"], json!(["content-group", "geometry-group"]));
    assert_eq!(
        title["content"]["children"][0]["children"][0]["children"][0]["text"],
        "SlotLords"
    );
    // Its nested Button points at the Button inside Card's main.
    let copy_button = by_id(&copy["shapes"][1]);
    assert_eq!(copy_button["shapeRef"], nested["id"]);
    let label = by_id(&copy_button["shapes"][0]);
    assert_eq!(
        label["content"]["children"][0]["children"][0]["children"][0]["text"],
        "Zum Bonus"
    );
    // Library: colour and typography, linked from the shapes.
    assert_eq!(b.colors[0]["name"], "red");
    assert_eq!(button_main["fills"][0]["fillColorRefId"], b.colors[0]["id"]);
    assert_eq!(b.typographies[0]["name"], "label");
    let leaf =
        &by_id(&button_main["shapes"][0])["content"]["children"][0]["children"][0]["children"][0];
    assert_eq!(leaf["typographyRefId"], b.typographies[0]["id"]);
    // Overrides that name a missing child are errors.
    let errs =
        build("component C 10x10\n  rect R 0,0 5x5\nboard B 100x100\n  use C 0,0 Nope=#fff\n")
            .err()
            .unwrap();
    assert!(
        errs[0].msg.contains("has no shape named 'Nope'"),
        "{errs:?}"
    );
}

#[test]
fn design_tokens_resolve_link_and_export() {
    let src = "tokens Base
  color color red=#D02425 ink=#222222
  radius radius md=12
  font-size font.size base=16 h2=\"{font.size.base} * 2\"
  font-family font.family heading=Montserrat
  typography typography.h2 font={font.family.heading} size={font.size.h2} weight=bold lh=1.2
tokens Light
  color color bg=#FFFFFF
tokens Dark
  color color bg=#0B1921
theme Light sets=Base,Light
theme Dark sets=Base,Dark
style h2 typo={typography.h2} {color.ink}
component Button 100x40 {color.red} r={radius.md}
  text Label 0,0 100x40 \"Go\" white
board B 400x300 {color.bg}
  rect Card 10,10 100x50 {color.red} stroke={color.ink}/1 r=0,0,{radius.md},{radius.md}
  rect Faded 10,70 100x50 {color.red}@0.5
  rect Literal 10,130 100x50 #D02425
  text Title 150,10 \"Hello\" style=h2
  use Button 150,100 Label.color={color.ink}
";
    let b = build(src).unwrap();
    let card = &shape(&b, "Card");
    assert_eq!(card["appliedTokens"]["fill"], "color.red");
    assert_eq!(card["appliedTokens"]["strokeColor"], "color.ink");
    assert_eq!(card["appliedTokens"]["r3"], "radius.md");
    assert!(card["appliedTokens"].get("r1").is_none());
    assert_eq!(card["r3"], 12.0);
    assert_eq!(card["fills"][0]["fillColor"], "#D02425");
    assert!(shape(&b, "Faded").get("appliedTokens").is_none());
    assert!(shape(&b, "B")["appliedTokens"]["fill"] == "color.bg");
    let title = &shape(&b, "Title");
    assert_eq!(title["appliedTokens"]["typography"], "typography.h2");
    assert_eq!(title["appliedTokens"]["fill"], "color.ink");
    let leaf = &title["content"]["children"][0]["children"][0]["children"][0];
    assert_eq!(leaf["fontSize"], "32");
    assert_eq!(leaf["fontWeight"], "700");
    assert_eq!(leaf["fontFamily"], "Montserrat");
    assert!(leaf.get("typographyRefId").is_none());
    // Overriding a part unlinks the typography, keeping the other parts' tokens.
    let b2 = build(&format!(
        "{src}  text Big 150,200 \"Big\" style=h2 size=40\n"
    ))
    .unwrap();
    let big = shape(&b2, "Big");
    assert!(
        big["appliedTokens"].get("typography").is_none(),
        "{}",
        big["appliedTokens"]
    );
    assert_eq!(big["appliedTokens"]["fontFamily"], "font.family.heading");
    assert!(big["appliedTokens"].get("fontSize").is_none());
    // The copy's label is recoloured with a token, the main's isn't.
    let shapes = b.pages[0].shapes();
    let labels: Vec<&Value> = shapes.iter().filter(|s| s["name"] == "Label").collect();
    assert_eq!(labels.len(), 2);
    assert!(
        labels
            .iter()
            .any(|l| l["appliedTokens"]["fill"] == "color.ink")
    );
    assert!(labels.iter().any(|l| l.get("appliedTokens").is_none()));
    // Hints: the faded fill can't stay linked; the literal matches a token.
    let notes: Vec<&str> = b.notes.iter().map(|d| d.msg.as_str()).collect();
    assert!(
        notes
            .iter()
            .any(|m| m.contains("isn't linked to token {color.red}")),
        "{notes:?}"
    );
    assert!(
        notes
            .iter()
            .any(|m| m.contains("'#D02425' is the value of token {color.red}")),
        "{notes:?}"
    );
    let json = b.tokens.as_ref().unwrap();
    assert_eq!(
        json["Base"]["typography"]["h2"]["$value"]["fontFamilies"],
        json!(["{font.family.heading}"])
    );
    assert_eq!(
        json["Base"]["font"]["family"]["heading"]["$value"],
        json!(["Montserrat"])
    );
    assert_eq!(json["$metadata"]["activeThemes"], json!(["/Light"]));
    assert_eq!(
        json["$metadata"]["tokenSetOrder"],
        json!(["Base", "Light", "Dark"])
    );

    // Another theme: values follow it.
    let doc = parse(src).unwrap();
    let dark = compile(
        &doc,
        &Ctx {
            base_dir: Path::new("."),
            name: "test",
            res: &FakeRes,
            themes: &["Dark".into()],
        },
    )
    .unwrap();
    assert_eq!(shape(&dark, "B")["fills"][0]["fillColor"], "#0B1921");
    assert_eq!(
        dark.tokens.unwrap()["$metadata"]["activeThemes"],
        json!(["/Dark"])
    );

    // Mistakes.
    let errs = |s: &str| -> Vec<String> {
        build(s)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|d| format!("{}: {}", d.line.unwrap_or(0), d.msg))
            .collect()
    };
    let e = errs(
        "tokens T\n  color c=#fff\n  radius r=4\nboard B 10x10 {c}\n  rect R 0,0 5x5 {r}\n  rect S 0,0 5x5 {nope}\n  rect Q 0,0 5x5 #000 r={c}\n",
    );
    assert!(
        e.iter()
            .any(|m| m.starts_with("5: '{r}' is a border-radius token, but this needs color")),
        "{e:?}"
    );
    assert!(
        e.iter()
            .any(|m| m.starts_with("6: unknown token '{nope}' (color tokens: c)")),
        "{e:?}"
    );
    assert!(
        e.iter().any(|m| m
            .starts_with("7: '{c}' is a color token, but this needs border-radius or dimension")),
        "{e:?}"
    );
    // Many tokens of the type: the closest, or none, never them all.
    let many: String = (1..=9).map(|i| format!("  color c.n{i}=#fff\n")).collect();
    let e = errs(&format!(
        "tokens T\n{many}board B 10x10\n  rect R 0,0 5x5 {{c.m1}}\n  rect S 0,0 5x5 {{x}}\n"
    ));
    assert!(
        e.iter()
            .any(|m| m.starts_with("12: unknown token '{c.m1}' (did you mean c.n1?)")),
        "{e:?}"
    );
    assert!(
        e.iter().any(|m| m.starts_with(
            "13: unknown token '{x}' (no color token is named like it; `kaku token` lists all 9)"
        )),
        "{e:?}"
    );
    let e = errs("tokens T\n  colour c=#fff\nboard B 10x10\n");
    assert!(
        e.iter()
            .any(|m| m.starts_with("2: unknown token type 'colour'")),
        "{e:?}"
    );
}

fn num(v: &Value, k: &str) -> f64 {
    v[k].as_f64()
        .unwrap_or_else(|| panic!("no number {k} in {v}"))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn flex_rows_share_space_and_align() {
    let b = build(
        "board B 300x100 layout=row gap=10 padding=20 align-items=center\n  rect A 50x20 #000\n  rect F h=40 w=fill #000\n  rect C 30x60 #000\nboard J 300x50 layout=row justify-content=space-between\n  rect J1 50x50\n  rect J2 50x50\n  rect J3 50x50\n",
    )
    .unwrap();
    let xy = |n: &str| (num(&shape(&b, n), "x"), num(&shape(&b, n), "y"));
    assert_eq!(xy("A"), (20.0, 40.0));
    assert_eq!(xy("F"), (80.0, 30.0));
    assert_eq!(num(&shape(&b, "F"), "width"), 160.0);
    assert_eq!(xy("C"), (250.0, 20.0));
    // J sits 100 to the right of B.
    assert_eq!(["J1", "J2", "J3"].map(|n| xy(n).0), [400.0, 525.0, 650.0]);
    let board = &shape(&b, "B");
    assert_eq!(board["layout"], "flex");
    assert_eq!(board["layoutFlexDir"], "row");
    assert_eq!(board["layoutAlignItems"], "center");
    assert_eq!(board["layoutPadding"]["p4"], 20.0);
    assert_eq!(shape(&b, "F")["layoutItemHSizing"], "fill");
    assert_eq!(shape(&b, "A")["layoutItemHSizing"], "fix");
    // Penpot lists a layout's children from the top layer down.
    assert_eq!(board["shapes"][0], shape(&b, "C")["id"]);
}

#[test]
fn columns_hug_their_content_and_texts_wrap_to_fill() {
    let b = build(
        "board Card w=100 h=hug layout=column gap=4 padding=10\n  text T \"aaaa bbbb cccc\" w=fill\n  rect R w=fill h=5\n",
    )
    .unwrap();
    let t = &shape(&b, "T");
    let r = &shape(&b, "R");
    assert_eq!(num(t, "width"), 80.0);
    assert_eq!(t["growType"], "auto-height");
    assert!(close(num(t, "height"), 33.6), "two lines: {}", t["height"]);
    assert_eq!(num(r, "width"), 80.0);
    assert!(close(num(r, "y"), 10.0 + 33.6 + 4.0));
    let card = &shape(&b, "Card");
    assert!(close(num(card, "height"), 10.0 + 33.6 + 4.0 + 5.0 + 10.0));
    assert_eq!(card["layoutItemVSizing"], "auto");
    assert_eq!(t["layoutItemVSizing"], "auto");
}

#[test]
fn grids_place_spans_and_cells() {
    let b = build(
        "board G 320x200 layout=grid cols=3 gap=10\n  rect A w=fill h=20\n  rect B w=fill h=20 span=2\n  rect C 10x10 col=3 row=2 justify-self=end\n  rect D w=fill h=30\n",
    )
    .unwrap();
    let bx = |n: &str| {
        let s = &shape(&b, n);
        [num(s, "x"), num(s, "y"), num(s, "width"), num(s, "height")]
    };
    assert_eq!(bx("A"), [0.0, 0.0, 100.0, 20.0]);
    assert_eq!(bx("B"), [110.0, 0.0, 210.0, 20.0]);
    assert_eq!(bx("C"), [310.0, 30.0, 10.0, 10.0]);
    assert_eq!(bx("D"), [0.0, 30.0, 100.0, 30.0]);
    let g = &shape(&b, "G");
    assert_eq!(g["layout"], "grid");
    assert_eq!(g["layoutGridColumns"].as_array().unwrap().len(), 3);
    assert_eq!(
        g["layoutGridColumns"][0],
        json!({"type": "flex", "value": 1.0})
    );
    assert_eq!(g["layoutGridRows"].as_array().unwrap().len(), 2);
    let cells = g["layoutGridCells"].as_object().unwrap();
    // A, B (two columns), C, D and the free cell in row 2.
    assert_eq!(cells.len(), 5);
    let cell_of = |n: &str| {
        let id = &shape(&b, n)["id"];
        cells
            .values()
            .find(|c| c["shapes"].as_array().unwrap().contains(id))
            .unwrap()
            .clone()
    };
    assert_eq!(cell_of("B")["columnSpan"], 2);
    assert_eq!(cell_of("C")["position"], "manual");
    assert_eq!(cell_of("C")["justifySelf"], "end");
    assert_eq!(
        (cell_of("D")["row"].clone(), cell_of("D")["column"].clone()),
        (json!(2), json!(1))
    );
    assert_eq!(g["shapes"][0], shape(&b, "D")["id"]);
}

#[test]
fn copies_in_layouts_fill_reflow_and_hide() {
    let b = build(
        "component Card w=100 h=hug layout=column padding=10 gap=5\n  text Title \"aa\" w=fill\n  rect Badge 0,0 10x10 absolute\n  rect Line w=fill h=2\nboard Page 400x300 layout=row gap=20 padding=20\n  use Card w=fill name=One\n  use Card name=Two Title=\"aaaa aaaa aaaa aaaa\" hide=Line\n",
    )
    .unwrap();
    let main = &shape(&b, "Card");
    assert!(close(num(main, "height"), 10.0 + 16.8 + 5.0 + 2.0 + 10.0));
    let one = &shape(&b, "One");
    let two = &shape(&b, "Two");
    // Page sits 100 to the right of the component's main (0..100).
    assert_eq!((num(one, "x"), num(one, "width")), (220.0, 240.0));
    assert_eq!((num(two, "x"), num(two, "width")), (480.0, 100.0));
    // The longer title wraps to two lines; the hidden line takes no space.
    assert!(
        close(num(two, "height"), 10.0 + 33.6 + 10.0),
        "{}",
        two["height"]
    );
    assert_eq!(one["layoutItemHSizing"], "fill");
    assert!(
        one["touched"]
            .as_array()
            .unwrap()
            .contains(&json!("layout-item-h-sizing"))
    );
    // The title of the wide copy is as wide as it.
    let titles: Vec<f64> = b.pages[0]
        .shapes()
        .iter()
        .filter(|s| s["name"] == "Title")
        .map(|s| num(s, "width"))
        .collect();
    assert!(titles.contains(&220.0), "{titles:?}");
    // The absolute badge stays where the component put it.
    let badges: Vec<f64> = b.pages[0]
        .shapes()
        .iter()
        .filter(|s| s["name"] == "Badge")
        .map(|s| num(s, "x"))
        .collect();
    assert!(
        badges.contains(&220.0) && badges.contains(&480.0),
        "{badges:?}"
    );
}

#[test]
fn layout_gaps_and_padding_link_tokens() {
    let b = build(
        "tokens T\n  spacing s md=12\nboard B w=hug h=hug layout=row gap={s.md} padding={s.md},4\n  rect A 10x10\n  rect C 10x10\n",
    )
    .unwrap();
    let board = &shape(&b, "B");
    assert_eq!((num(board, "width"), num(board, "height")), (40.0, 34.0));
    let t = &board["appliedTokens"];
    assert_eq!(
        (t["rowGap"].clone(), t["columnGap"].clone()),
        (json!("s.md"), json!("s.md"))
    );
    assert_eq!(
        (t["p1"].clone(), t["p3"].clone()),
        (json!("s.md"), json!("s.md"))
    );
    assert!(t.get("p2").is_none());
    assert_eq!(board["layoutItemHSizing"], "auto");
}

#[test]
fn layout_mistakes_are_explained() {
    let errs = |src: &str| -> String {
        build(src)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|d| d.msg)
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(errs("board B 100x100 layout=row\n  rect R 10,10 5x5\n").contains("remove X,Y"));
    assert!(
        errs("component C 10x10\nboard B 100x100 layout=row\n  use C 10,10\n")
            .contains("remove X,Y")
    );
    assert!(errs("board B 100x100\n  rect R 0,0 w=fill h=5\n").contains("w=fill only works"));
    assert!(errs("board B 100x100 layout=column wrap\n").contains("'wrap' works with layout=row"));
    assert!(errs("board B 100x100 gap=4\n").contains("gap= needs layout="));
    assert!(
        errs("board B 100x100 layout=row\n  rect R 5x5 col=2\n")
            .contains("for a shape in a board with layout=grid")
    );
    assert!(
        errs("board B 100x100 layout=grid cols=2\n  rect R 5x5 span=3\n")
            .contains("span=3, but grid 'B' has 2 columns")
    );
    assert!(errs("board B layout=row\n").contains("needs a size"));
    // 'absolute' keeps X,Y.
    let b = build("board B 100x100 layout=row\n  rect R 10,10 5x5 absolute\n").unwrap();
    assert_eq!(num(&shape(&b, "R"), "x"), 10.0);
    assert_eq!(shape(&b, "R")["layoutItemAbsolute"], true);
}

#[test]
fn variants_make_one_component_set() {
    let b = build(
        "component Card w=100 h=40 #FFFFFF layout=row padding=10\n  variant Size=S\n  variant Size=L w=200 #000000 Label.size=20\n  text Label \"Hi\" size=10\nboard Page 0,200 400x200\n  use Card 0,0 name=Small\n  use Card 0,50 name=Large Size=L\n",
    )
    .unwrap();
    let shapes = &b.pages[0].shapes();
    let sets: Vec<&Value> = shapes
        .iter()
        .filter(|s| s["isVariantContainer"] == true)
        .collect();
    assert_eq!(sets.len(), 1);
    let set = sets[0];
    assert_eq!(set["name"], "Card");
    assert_eq!(set["layout"], "flex");
    assert_eq!(set["strokes"][0]["strokeColor"], "#bb97d8");
    assert!(set.get("componentId").is_none());
    // The mains side by side: 30 padding, 20 apart, hugged.
    assert_eq!((num(set, "width"), num(set, "height")), (380.0, 100.0));
    let mains: Vec<&Value> = shapes
        .iter()
        .filter(|s| s["variantId"] == set["id"])
        .collect();
    assert_eq!(mains.len(), 2);
    assert_eq!(mains[0]["name"], "Card");
    let main_of = |v: &str| *mains.iter().find(|m| m["variantName"] == v).unwrap();
    assert_eq!(num(main_of("S"), "width"), 100.0);
    assert_eq!(num(main_of("L"), "width"), 200.0);
    assert_eq!(num(main_of("L"), "x"), 30.0 + 100.0 + 20.0);
    assert_eq!(b.components.len(), 2);
    for c in &b.components {
        assert_eq!(c["name"], "Card");
        assert_eq!(c["variantId"], set["id"]);
    }
    let record = |v: &str| {
        b.components
            .iter()
            .find(|c| c["variantProperties"] == json!([{"name": "Size", "value": v}]))
            .unwrap()
    };
    // Copies are copies of the variant they ask for, the first by default.
    let (small, large) = (shape(&b, "Small"), shape(&b, "Large"));
    assert_eq!(small["componentId"], record("S")["id"]);
    assert_eq!(large["componentId"], record("L")["id"]);
    assert_eq!(large["shapeRef"], main_of("L")["id"]);
    assert_eq!(num(&large, "width"), 200.0);
    assert_eq!(large["fills"][0]["fillColor"], "#000000");
    assert!(large.get("touched").is_none());
}

#[test]
fn variant_lines_change_layouts_and_every_shape_named() {
    let b = build(
        "component Item w=100 h=hug layout=column padding=5 gap=5\n  variant Shape=Tall\n  variant Shape=Row layout=row\n  rect A w=20 h=20\n  rect B w=20 h=20\ncomponent List w=300 h=hug layout=grid cols=3 gap=10\n  variant View=Grid\n  variant View=List layout=column Card.Shape=Row hide=Card/B\n  use Item name=Card w=fill\n  use Item name=Card w=fill\nboard Page 400x400 layout=column\n  use List w=fill View=List name=Products\n  use Item hidden name=Spare\n",
    )
    .unwrap();
    let shapes = &b.pages[0].shapes();
    let list = &shape(&b, "Products");
    let cards: Vec<&Value> = shapes
        .iter()
        .filter(|s| s["parentId"] == list["id"])
        .collect();
    assert_eq!(cards.len(), 2);
    for card in &cards {
        // Every Card is a Row, as wide as the list, its B hidden.
        assert_eq!(card["layoutFlexDir"], "row");
        assert_eq!(num(card, "width"), 400.0);
        assert_eq!(num(card, "height"), 30.0);
        let b_shape = shapes
            .iter()
            .find(|s| s["parentId"] == card["id"] && s["name"] == "B")
            .unwrap();
        assert_eq!(b_shape["hidden"], true);
    }
    assert_eq!(num(list, "height"), 30.0 + 10.0 + 30.0);
    assert_eq!(list["layoutFlexDir"], "column");
    assert!(list.get("layoutGridColumns").is_none());
    // A copy can be hidden, and takes no room in the layout.
    let spare = &shape(&b, "Spare");
    assert_eq!(spare["hidden"], true);
    assert_eq!(num(spare, "y"), num(list, "y"));
}

#[test]
fn variants_show_what_the_component_hides() {
    let b = build(
        "component Bar w=200 h=hug layout=row gap=10\n  variant Device=Desktop\n  variant Device=Mobile show=Menu,Btn/Icon hide=Links\n  rect Links w=50 h=20\n  rect Menu w=20 h=20 hidden\n  use Btn name=Btn hide=Icon\ncomponent Btn w=hug h=hug layout=row\n  rect Icon w=10 h=10\n  rect Label w=30 h=10\nboard Page 400x400 layout=column\n  use Bar name=Wide\n  use Bar name=Narrow Device=Mobile\n",
    )
    .unwrap();
    let shapes = &b.pages[0].shapes();
    let child = |parent: &Value, name: &str| -> Value {
        shapes
            .iter()
            .find(|s| s["parentId"] == parent["id"] && s["name"] == name)
            .unwrap()
            .clone()
    };
    let hidden = |s: &Value| s["hidden"] == true;
    let wide = &shape(&b, "Wide");
    assert!(!hidden(&child(wide, "Links")));
    assert!(hidden(&child(wide, "Menu")));
    assert!(hidden(&child(&child(wide, "Btn"), "Icon")));
    let narrow = &shape(&b, "Narrow");
    assert!(hidden(&child(narrow, "Links")));
    assert!(!hidden(&child(narrow, "Menu")));
    assert!(!hidden(&child(&child(narrow, "Btn"), "Icon")));
}

#[test]
fn variant_mistakes_are_explained() {
    let errs = |src: &str| -> Vec<String> {
        build(src)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|d| d.msg)
            .collect()
    };
    let base = "component C w=50 h=20\n  variant Size=M\n";
    let has = |src: String, want: &str| {
        let e = errs(&src);
        assert!(e.iter().any(|m| m.contains(want)), "{want}: {e:?}");
    };
    has(
        format!("{base}  variant Size=M\n"),
        "two variants have the same values",
    );
    has(
        format!("{base}  variant Tone=Red\n"),
        "gives no value for property 'Size'",
    );
    has(
        format!("{base}  variant w=10\n"),
        "a variant needs a property value",
    );
    has(
        format!("{base}  variant Size=L 10,10\n"),
        "takes no position or size",
    );
    has(
        format!("{base}  variant Size=L Nope.fill=red\n"),
        "has no shape named 'Nope'",
    );
    has(
        format!("{base}board B 100x100\n  use C 0,0 Size=XL\n"),
        "no variant has Size=XL (variants: Size=M)",
    );
    has(
        format!("{base}board B 100x100\n  use C 0,0 Tone=Red\n"),
        "its variants' properties: Size",
    );
    has(
        format!("{base}  variant Size=L show=R\n  rect R 0,0 5x5\n"),
        "show=R: 'R' isn't hidden in 'C'",
    );
    has(
        format!(
            "{base}  variant Size=L show=D/R\n  use D 0,0 name=D\ncomponent D 10x10\n  rect R 0,0 5x5 hidden\n"
        ),
        "show=D/R: 'R' isn't hidden by hide= on the copy 'D'",
    );
    has("variant Size=M\n".into(), "variant");
    has("board B 10x10\n  variant Size=M\n".into(), "variant");
    // A broken set says so once, on its lines, not on every copy.
    let e = errs(&format!(
        "{base}  variant Size=M\nboard B 100x100\n  use C 0,0 Size=M\n"
    ));
    assert_eq!(e.len(), 1, "{e:?}");
    // A mistake inside a component is reported once, not per variant.
    let e = errs("component C w=50 h=20\n  variant Size=M\n  variant Size=L\n  rect R 0,0 5\n");
    assert_eq!(e.len(), 1, "{e:?}");
}

#[test]
fn ids_are_stable() {
    let src = "board B 10x10\n  rect R 0,0 5x5\n";
    let a = build(src).unwrap();
    let b = build(src).unwrap();
    assert_eq!(shape(&a, "R")["id"], shape(&b, "R")["id"]);
}

#[test]
fn an_image_used_many_times_is_embedded_once() {
    // The same file twice, and again by another path.
    let b = build(
        "board B 300x100\n  image A 0,0 10x10 \"docs/examples/cooking-pot.png\"\n  image C 20,0 10x10 \"docs/examples/cooking-pot.png\"\n  image D 40,0 10x10 \"docs/examples/./cooking-pot.png\"\n",
    )
    .unwrap();
    assert_eq!(b.media.len(), 1);
    let id = |name| shape(&b, name)["fills"][0]["fillImage"]["id"].clone();
    assert_eq!(id("A"), b.media[0].media["id"]);
    assert_eq!(id("C"), id("A"));
    assert_eq!(id("D"), id("A"));
}

fn first_error(src: &str) -> String {
    match build(src) {
        Err(e) => e[0].msg.clone(),
        Ok(_) => panic!("no error in {src}"),
    }
}

#[test]
fn quoted_names_are_override_and_hide_targets() {
    let b = build(
        "component Row w=200 h=hug layout=column\n  text \"Meta text\" \"a\"\n  text Status \"b\"\n  text \"Side note\" \"c\"\nboard B 400x100\n  use Row 0,0 \"Meta text\"=\"20 min\" \"Meta text\".color=#ff0000 hide=Status,\"Side note\"\n",
    )
    .unwrap();
    let shapes = b.pages[0].shapes();
    // The copy's shapes come after the main's.
    let meta = shapes.iter().rfind(|s| s["name"] == "Meta text").unwrap();
    let leaf = &meta["content"]["children"][0]["children"][0]["children"][0];
    assert_eq!(leaf["text"], "20 min");
    assert_eq!(leaf["fills"][0]["fillColor"], "#FF0000");
    let hidden: Vec<_> = shapes
        .iter()
        .filter(|s| s["hidden"] == true)
        .map(|s| s["name"].clone())
        .collect();
    assert_eq!(hidden, [json!("Status"), json!("Side note")]);
    // And in a variant line.
    assert!(
        build(
            "component C w=100 h=hug layout=column\n  variant S=A\n  variant S=B \"Meta text\"=\"x\" hide=\"Side note\"\n  text \"Meta text\" \"a\"\n  text \"Side note\" \"b\"\n",
        )
        .is_ok()
    );
    assert!(first_error("palette \"my red\"=#FF0000\n").contains("palette names are one word"));
}

#[test]
fn what_copies_cannot_change_is_explained() {
    let card = "component Card w=200 h=hug layout=column padding=16\n  rect Bar w=fill h=20 #000000\n  text Title \"Hi\"\n";
    let e = first_error(&format!(
        "{card}board B 400x200\n  use Card 0,0 padding=24\n"
    ));
    assert!(
        e.starts_with("a copy can't set 'padding=': a copy takes w=, h="),
        "{e}"
    );
    assert!(
        e.ends_with("give 'Card' a variant with padding=24 and pick it on the copy"),
        "{e}"
    );
    let e = first_error(&format!("{card}board B 400x200\n  use Card 0,0 Bar.w=20\n"));
    assert!(e.starts_with("a copy can't change 'Bar.w=':"), "{e}");
    assert!(e.contains("size the copy itself (w=20)"), "{e}");
    let e = first_error(&format!(
        "{card}board B 400x200\n  use Card 0,0 Bar.stroke=#000/1\n"
    ));
    assert!(
        e.contains("for another stroke, give 'Card' a variant with Bar.stroke=#000/1"),
        "{e}"
    );
    let e = first_error(&format!(
        "{card}board B 400x200\n  use Card 0,0 Bar.color=#fff\n"
    ));
    assert!(
        e.contains("'Bar' isn't one: set its fill with Bar=C"),
        "{e}"
    );
    let e = first_error(&format!(
        "{card}board B 400x200\n  use Card 0,0 Title.fill=#fff\n"
    ));
    assert!(e.contains("set its colour with Title.color=C"), "{e}");
    // A variant that sets a copy's own layout options.
    let e = first_error(&format!(
        "{card}component F w=300 h=hug layout=column\n  variant D=A\n  variant D=B Cook.padding=8\n  use Card name=Cook\n"
    ));
    assert!(
        e.starts_with("'Cook' is a copy of 'Card', and a copy can't set 'padding='"),
        "{e}"
    );
    assert!(
        e.contains("give component 'Card' a variant with padding=8"),
        "{e}"
    );
    // A variant may still size a copy.
    assert!(
        build(&format!(
            "{card}component F w=300 h=hug layout=column\n  variant D=A\n  variant D=B Cook.w=100\n  use Card name=Cook\n"
        ))
        .is_ok()
    );
}

#[test]
fn unknown_names_are_listed_closest_first() {
    let e = first_error(
        "tokens Core\n  typography web.logo font=Inter size=20\nstyle body size=14\nboard B 100x100\n  text T 0,0 \"x\" style=logo\n",
    );
    assert_eq!(
        e,
        "unknown style 'logo' (styles: body); for the typography token, write typo={web.logo}"
    );
    let e = first_error(
        "component Icon/pen 10x10\n  rect R 0,0 5x5\ncomponent Logo/Full 10x10\n  rect R 0,0 5x5\nboard B 100x100\n  use Brand/Logo 0,0\n",
    );
    assert!(e.contains("(components: Logo/Full, Icon/pen)"), "{e}");
    let many: Vec<String> = (0..30).map(|i| format!("n{i:02}")).collect();
    let list = known_names(many.iter().map(String::as_str).collect(), "x");
    assert!(list.ends_with("n19, ... and 10 more"), "{list}");
    let e = first_error("board B w=hug h=hug layout=row gap=-10\n");
    assert!(
        e.starts_with("gap can't be negative ('-10'): to overlap shapes"),
        "{e}"
    );
}

#[test]
fn align_on_a_text_without_a_box_is_a_warning() {
    let warned = |src: &str| -> Vec<String> {
        build(src)
            .unwrap()
            .notes
            .iter()
            .filter(|d| d.msg.contains("does nothing here"))
            .map(|d| format!("{}: {}", d.line.unwrap_or(0), d.msg))
            .collect()
    };
    let w = warned("board B 300x100\n  text T 10,10 \"Hi\" align=center\n");
    assert_eq!(
        w,
        [
            "2: align=center does nothing here: a text without a box is as wide as its line. Give it w=N or WxH to align it in that width"
        ]
    );
    let w = warned("board B w=300 h=hug layout=column\n  text T \"Hi\" align=right\n");
    assert!(
        w[0].ends_with("Give it w=fill to align it across its layout, or w=N"),
        "{w:?}"
    );
    // A box, more than one line, a style's alignment, a variant that
    // gives it a box, a copy whose text has two lines: nothing to say.
    for src in [
        "board B 300x100\n  text T 10,10 w=200 \"Hi\" align=center\n",
        "board B 300x100\n  text T 10,10 200x40 \"Hi\" align=center\n",
        "board B 300x100\n  text T 10,10 \"Hi\\nthere\" align=center\n",
        "board B 300x100\n  text T 10,10 \"Hi\" align=left\n",
        "style c align=center\nboard B 300x100\n  text T 10,10 \"Hi\" style=c\n",
        "component C w=hug h=hug layout=column\n  variant S=A\n  variant S=B T.w=100\n  text T \"Hi\" align=center\n",
        "component C w=hug h=hug layout=column\n  text T \"Hi\" align=center\nboard B 300x100\n  use C 0,0 T=\"Two\\nlines\"\n",
    ] {
        assert!(warned(src).is_empty(), "{src}");
    }
}

#[test]
fn a_hidden_fill_shape_is_not_short_of_space() {
    let b = build(
        "board B 0,0 500x200
  use Row 20,20 Device=Mobile
component Row 300x40 layout=row gap=8
  variant Device=Desktop
  variant Device=Mobile w=200 hide=Rule
  text Label \"Label\"
  rect Rule w=fill h=1 #999999
",
    )
    .unwrap();
    let notes: Vec<&str> = b.notes.iter().map(|d| d.msg.as_str()).collect();
    assert!(!notes.iter().any(|m| m.contains("no space")), "{notes:?}");
}

#[test]
fn spans_are_split_from_plain_text() {
    use super::text::spans;
    let s =
        |names: &[&str], t: &str| (names.iter().map(|n| n.to_string()).collect(), t.to_string());
    assert_eq!(
        spans("[const]{.kw} x = [\"a\"]{.str .em};"),
        vec![
            s(&["kw"], "const"),
            s(&[], " x = "),
            s(&["str", "em"], "\"a\""),
            s(&[], ";")
        ]
    );
    // Brackets that don't make a span stay as written.
    for plain in ["items[0]", "[a] {.kw}", "[a]{kw}", "[a]{.}", "[[a]{.kw}"] {
        let parts = spans(plain);
        assert!(
            parts.iter().any(|(n, _)| n.is_empty()),
            "{plain}: {parts:?}"
        );
        let text: String = parts.iter().map(|(_, t)| t.as_str()).collect();
        if plain != "[[a]{.kw}" {
            assert_eq!(text, plain);
        }
    }
    assert_eq!(spans("[[a]{.kw}"), vec![s(&[], "["), s(&["kw"], "a")]);
}

#[test]
fn spans_take_their_styles_colour_font_and_flags() {
    let b = build(
        "style kw #FF0000 weight=bold
style com color=#888888 italic font=\"Fira Code\"
board B 0,0 400x100
  text T 10,10 \"[if]{.kw} x **then [y]{.com}** z\" #000000
  use C 10,50 Label=\"[a]{.kw}b\"
component C 100x20
  text Label 0,0 \"x\"
",
    )
    .unwrap();
    let t = shape(&b, "T");
    let leaves = t["content"]["children"][0]["children"][0]["children"]
        .as_array()
        .unwrap();
    let texts: Vec<&str> = leaves.iter().map(|l| l["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["if", " x ", "then ", "y", " z"]);
    assert_eq!(leaves[0]["fills"][0]["fillColor"], "#FF0000");
    assert_eq!(leaves[0]["fontWeight"], "700");
    assert_eq!(leaves[1]["fills"][0]["fillColor"], "#000000");
    // Bold carries into the span, which adds its own font and slant.
    assert_eq!(leaves[3]["fontWeight"], "700");
    assert_eq!(leaves[3]["fontStyle"], "italic");
    assert_eq!(leaves[3]["fontFamily"], "Fira Code");
    assert_eq!(leaves[3]["fills"][0]["fillColor"], "#888888");
    assert_eq!(leaves[4]["fontWeight"], "400");
    // Overrides take spans too.
    let labels: Vec<Value> = b.pages[0]
        .shapes()
        .into_iter()
        .filter(|s| s["name"] == "Label")
        .collect();
    assert!(labels.iter().any(|l| {
        l["content"]["children"][0]["children"][0]["children"][0]["fills"][0]["fillColor"]
            == "#FF0000"
    }));
    // An unknown style is an error.
    let Err(e) = build("board B 0,0 100x100\n  text T 0,0 \"[a]{.nope}\"\n") else {
        panic!("an unknown span style compiles");
    };
    assert!(e[0].msg.contains("unknown style 'nope'"), "{e:?}");
}
