//! JSON commands for the thin Kotlin/browser bindings; the desktop uses the same Rust models directly.
use crate::{
    block_categories::Categories,
    blocks::{self, Block, Version},
    model::Page,
    selection::{self, Transform},
};
use serde::Deserialize;
use serde_json::{json, Value};
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum BlockRequest {
    Parse {
        text: String,
    },
    Stamp {
        text: String,
    },
    Metadata {
        #[serde(default)]
        id: String,
        text: String,
    },
    PickFirst {
        a: String,
        b: String,
    },
    Rename {
        text: String,
        name: String,
        now: i64,
    },
    Category {
        text: String,
        name: String,
        now: i64,
    },
    Delete {
        text: String,
        now: i64,
    },
    Capture {
        name: String,
        page: Page,
        now: i64,
        #[serde(default)]
        round_dimensions: bool,
    },
    Load {
        text: String,
    },
    Place {
        text: String,
        x: f64,
        y: f64,
        namespace: String,
        #[serde(default)]
        w: Option<f64>,
        #[serde(default)]
        h: Option<f64>,
        #[serde(default)]
        others: Page,
        #[serde(default)]
        radius: f64,
    },
    MainId {
        name: String,
    },
    ConflictId {
        name: String,
    },
    Hash {
        text: Option<String>,
    },
    Touch {
        text: String,
        now: i64,
    },
    BlankTombstone {
        now: i64,
    },
}
pub fn block_operation(input: &str) -> Result<String, String> {
    let request: BlockRequest =
        serde_json::from_str(input).map_err(|e| format!("Ungültiger Bausteinbefehl: {e}"))?;
    let out = match request {
        BlockRequest::Parse {text} => {
            let version=Version::read("", &text)?;
            let mut value:Value=serde_json::from_str(&text).map_err(|e|e.to_string())?;
            let o=value.as_object_mut().ok_or("Ungültiger Baustein.")?;
            for key in ["w", "h"] {
                let n=o.get(key).and_then(Value::as_f64).filter(|n|n.is_finite()).unwrap_or(0.);
                o.insert(key.into(),json!(n));
            }
            o.insert("created".into(),json!(version.created));
            if !o.get("elements").is_some_and(Value::is_array) { o.insert("elements".into(),json!([])); }
            value
        }
        BlockRequest::Stamp {text} => json!(Version::read("",&text)?.stamp()),
        BlockRequest::Metadata { id, text } => {
            let v = Version::read(&id, &text)?;
            json!({"id":v.id,"name":v.name,"created":v.created,"modified":v.modified,"gone":v.gone,"cat":v.cat})
        }
        BlockRequest::PickFirst { a, b } => {
            let a = Version::read("a", &a)?;
            let b = Version::read("b", &b)?;
            json!(std::ptr::eq(Version::better(&a, &b), &a))
        }
        BlockRequest::Rename { text, name, now } => {
            json!(Version::read("", &text)?.renamed(&name, now)?)
        }
        BlockRequest::Category { text, name, now } => {
            json!(Version::read("", &text)?.categorized(&name, now)?)
        }
        BlockRequest::Delete { text, now } => json!(Version::read("", &text)?.tombstone(now)?),
        BlockRequest::Capture { name, page, now, round_dimensions } => {
            if page
                .elements
                .iter()
                .all(|e| matches!(e, crate::Element::Image(_)))
            {
                Value::Null
            } else {
                let mut block=Block::capture(&name, page.elements, now)?;
                if round_dimensions {
                    block.w=(block.w*100.).round()/100.;
                    block.h=(block.h*100.).round()/100.;
                }
                json!(block.json()?)
            }
        }
        BlockRequest::Load { text } => {
            serde_json::to_value(Block::read(&text)?).map_err(|e| e.to_string())?
        }
        BlockRequest::Place {
            text,
            mut x,
            mut y,
            namespace,
            w,
            h,
            others,
            radius,
        } => {
            for (coordinate, size) in [(&mut x, w), (&mut y, h)] {
                if let Some(size) = size {
                    if !size.is_finite() || size <= 0. {
                        return Err("Ungültige Seitengrösse.".into());
                    }
                    *coordinate = coordinate.clamp(0., size);
                }
            }
            let mut elements = Block::read(&text)?.placed(x, y, &namespace)?;
            if let Some((dx, dy)) = crate::snap::snap_group(&elements, &others.elements, radius) {
                elements = elements
                    .iter()
                    .map(|e| {
                        selection::transform(
                            e,
                            Transform {
                                dx,
                                dy,
                                ..Default::default()
                            },
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
            }
            serde_json::to_value(elements).map_err(|e| e.to_string())?
        }
        BlockRequest::MainId { name } => json!(blocks::id_of_main(&name)),
        BlockRequest::ConflictId { name } => json!(blocks::id_of_conflict(&name)),
        BlockRequest::Hash { text } => json!(blocks::hash_of(text.as_deref())),
        BlockRequest::Touch {text,now}=>json!(blocks::touch(Version::read("",&text)?.stamp(),now)?),
        BlockRequest::BlankTombstone {now}=>json!(serde_json::to_string(&json!({"created":now,"modified":now,"name":"Baustein","w":0,"h":0,"gone":true,"elements":[]})).map_err(|e|e.to_string())?),
    };
    serde_json::to_string(&out).map_err(|e| e.to_string())
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum CategoryRequest {
    Read {
        #[serde(default)]
        now: i64,
        #[serde(default = "yes")]
        keep_all: bool,
    },
    Add {
        name: String,
        now: i64,
    },
    Remove {
        key: String,
        now: i64,
    },
    Rename {
        key: String,
        name: String,
        now: i64,
    },
    Merge {
        other: String,
        now: i64,
    },
    List {
        blocks: Vec<String>,
    },
}
fn yes() -> bool {
    true
}
pub fn category_operation(input: &str, command: &str) -> Result<String, String> {
    let mut categories = Categories::read(input)?;
    let before: Value =
        serde_json::from_str(&categories.write(0, true)?).map_err(|e| e.to_string())?;
    let request: CategoryRequest =
        serde_json::from_str(command).map_err(|e| format!("Ungültiger Kategorienbefehl: {e}"))?;
    let (now, keep_all, list) = match request {
        CategoryRequest::Read { now, keep_all } => (now, keep_all, categories.list(&[])),
        CategoryRequest::Add { name, now } => {
            categories.add(&name, now)?;
            (now, true, categories.list(&[]))
        }
        CategoryRequest::Remove { key, now } => {
            categories.remove(&key, now)?;
            (now, true, categories.list(&[]))
        }
        CategoryRequest::Rename { key, name, now } => {
            categories.rename(&key, &name, now)?;
            (now, true, categories.list(&[]))
        }
        CategoryRequest::Merge { other, now } => {
            categories = categories.merged(&Categories::read(&other)?, now)?;
            (now, true, categories.list(&[]))
        }
        CategoryRequest::List { blocks } => (0, true, categories.list(&blocks)),
    };
    let file = categories.write(now, keep_all)?;
    let after: Value = serde_json::from_str(&file).map_err(|e| e.to_string())?;
    let cats = after["cats"]
        .as_object()
        .ok_or("Ungültige Kategorienliste.")?;
    let delta: serde_json::Map<String, Value> = cats
        .iter()
        .filter(|(key, value)| before["cats"].get(key.as_str()) != Some(value))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    serde_json::to_string(&json!({"file":file,"cats":cats,"delta":delta,"list":list}))
        .map_err(|e| e.to_string())
}
