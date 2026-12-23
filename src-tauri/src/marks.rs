use serde::Serialize;
use serde_json::{json, Value};

use crate::player::{self, Client};

#[derive(Serialize, Debug, PartialEq)]
pub struct Chapter {
    pub t: f64,
    pub title: String,
}

/// Rozdziały z opisu i „najczęściej odtwarzane” (sekunda, 0..1) z tej samej odpowiedzi.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Marks {
    pub chapters: Vec<Chapter>,
    pub heat: Vec<(f64, f64)>,
}

const BAR: &str = "playerOverlays.playerOverlayRenderer.decoratedPlayerBarRenderer.decoratedPlayerBarRenderer.playerBar.multiMarkersPlayerBarRenderer.markersMap";
const LISTS: &str =
    "frameworkUpdates.entityBatchUpdate.mutations.payload.macroMarkersListEntity.markersList";

// sekundy przychodzą raz jako liczba, raz jako tekst
fn seconds(v: &Value, key: &str) -> Option<f64> {
    let v = v.get(key)?;
    let ms = v.as_f64().or_else(|| v.as_str()?.parse().ok())?;
    Some(ms / 1000.0)
}

pub fn each<'a>(data: &'a Value, path: &str) -> impl Iterator<Item = &'a Value> {
    let path = format!("/{}", path.replace('.', "/"));
    data.pointer(&path)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn parse(data: &Value) -> Marks {
    // rozdziały autora wygrywają z tymi, które YouTube wymyślił sam
    let map: Vec<&Value> = each(data, BAR).collect();
    let pick = ["DESCRIPTION_CHAPTERS", "AUTO_CHAPTERS"]
        .iter()
        .find_map(|k| map.iter().find(|m| m["key"] == **k));
    let chapters = pick
        .into_iter()
        .flat_map(|m| each(m, "value.chapters"))
        .filter_map(|c| {
            let c = c.get("chapterRenderer")?;
            let title = c["title"]["simpleText"].as_str()?.trim();
            Some(Chapter {
                t: seconds(c, "timeRangeStartMillis")?,
                title: title.to_string(),
            })
        })
        .collect();
    let heat = each(data, "frameworkUpdates.entityBatchUpdate.mutations")
        .filter_map(|m| m.pointer("/payload/macroMarkersListEntity/markersList"))
        .find(|l| l["markerType"] == "MARKER_TYPE_HEATMAP")
        .into_iter()
        .flat_map(|l| each(l, "markers"))
        .filter_map(|m| {
            let v = m.get("intensityScoreNormalized")?.as_f64()?;
            Some((seconds(m, "startMillis")?, v.clamp(0.0, 1.0)))
        })
        .collect();
    Marks { chapters, heat }
}

/// Strona filmu dla gościa; bez maski odpowiedź ma 0,5-1 MB, z maską kilka do kilkudziesięciu KB.
pub async fn next(fields: Value, lang: &str, mask: &str) -> Result<Value, String> {
    if player::rate_limited() {
        return Err("rate limited".into());
    }
    let spec = player::spec(Client::Web);
    let http = player::client(spec.user_agent, 12, true).ok_or("http client")?;
    crate::pace::turn().await?;
    let lang = crate::lyrics::Lang::of(lang);
    let mut body = json!({
        "context": crate::innertube::context(json!({ "clientName": spec.name, "clientVersion": spec.version, "hl": lang.hl, "gl": lang.gl })),
    });
    if let (Some(b), Value::Object(f)) = (body.as_object_mut(), fields) {
        b.extend(f);
    }
    let res = http
        .post("https://www.youtube.com/youtubei/v1/next?prettyPrint=false")
        .header("Content-Type", "application/json")
        .header("Origin", "https://www.youtube.com")
        .header("X-YouTube-Client-Name", spec.client_id.to_string())
        .header("X-YouTube-Client-Version", spec.version)
        .header("X-Goog-FieldMask", mask)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    crate::pace::seen(res.status().as_u16());
    if !res.status().is_success() {
        return Err(format!("next http {}", res.status().as_u16()));
    }
    res.json().await.map_err(|e| e.to_string())
}

pub async fn track_marks(video_id: String) -> Result<Marks, String> {
    crate::stream::validate_video_id(&video_id)?;
    let mask = format!(
        "{BAR}.key,{BAR}.value.chapters.chapterRenderer.title,{BAR}.value.chapters.chapterRenderer.timeRangeStartMillis,{LISTS}.markerType,{LISTS}.markers"
    );
    Ok(parse(
        &next(json!({ "videoId": video_id }), "en", &mask).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::{parse, Chapter, Marks};
    use serde_json::json;

    fn chapter(title: &str, ms: u64) -> serde_json::Value {
        json!({ "chapterRenderer": { "title": { "simpleText": title }, "timeRangeStartMillis": ms } })
    }

    #[test]
    fn chapters_of_the_author_and_the_heatmap_are_read() {
        let bar = json!([
            { "key": "AUTO_CHAPTERS", "value": { "chapters": [chapter("Auto", 0)] } },
            { "key": "DESCRIPTION_CHAPTERS", "value": { "chapters": [chapter("Intro ", 0), chapter("Second", 194_000)] } }
        ]);
        let data = json!({
            "playerOverlays": { "playerOverlayRenderer": { "decoratedPlayerBarRenderer": { "decoratedPlayerBarRenderer": {
                "playerBar": { "multiMarkersPlayerBarRenderer": { "markersMap": bar } } } } } },
            "frameworkUpdates": { "entityBatchUpdate": { "mutations": [
                {},
                { "payload": { "macroMarkersListEntity": { "markersList": {
                    "markerType": "MARKER_TYPE_HEATMAP",
                    "markers": [
                        { "startMillis": "0", "durationMillis": "2020", "intensityScoreNormalized": 1 },
                        { "startMillis": "2020", "intensityScoreNormalized": 0.5 }
                    ] } } } }
            ] } }
        });
        let got = parse(&data);
        let want = |t: f64, title: &str| Chapter {
            t,
            title: title.into(),
        };
        assert_eq!(got.chapters, [want(0.0, "Intro"), want(194.0, "Second")]);
        assert_eq!(got.heat, [(0.0, 1.0), (2.02, 0.5)]);
        assert_eq!(parse(&json!({})), Marks::default());
    }

    #[tokio::test]
    #[ignore = "sieć"]
    async fn a_real_mix_has_chapters() {
        let got = super::track_marks("cu_vihKMWeA".into()).await.unwrap();
        assert!(got.chapters.len() > 10 && got.heat.len() > 50, "{got:?}");
    }
}
