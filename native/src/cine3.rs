//! OpenTimelineIO interchange for handing an editable Liemo cut to Cine3.
//! Only picture/sound placement is translated; Liemo-specific effects stay in metadata.
use crate::model::types::Clip;
use crate::storage::{self, ProjectRecord};
use serde_json::{json, Value};

fn rt(seconds: f64, fps: u32) -> Value {
    let rate = fps.max(1);
    json!({"OTIO_SCHEMA": "RationalTime.1", "value": (seconds.max(0.0) * rate as f64).round(), "rate": rate})
}

fn range(start: f64, duration: f64, fps: u32) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "start_time": rt(start, fps), "duration": rt(duration, fps)})
}

fn file_url(path: &str) -> String {
    let mut url = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

fn item(c: &Clip, fps: u32) -> Value {
    let media = storage::get_media(&c.asset);
    let source = media.as_ref().map(|m| m.path.to_string_lossy().to_string());
    let speed = c.speed().max(0.001);
    let reference = match source {
        Some(path) => json!({"OTIO_SCHEMA": "ExternalReference.1", "target_url": file_url(&path), "available_range": range(0.0, media.as_ref().map_or(c.in_ + c.dur * speed, |m| m.dur), fps)}),
        None => json!({"OTIO_SCHEMA": "MissingReference.1"}),
    };
    let effects = if (speed - 1.0).abs() > 0.001 {
        vec![json!({"OTIO_SCHEMA": "LinearTimeWarp.1", "time_scalar": speed})]
    } else { vec![] };
    json!({"OTIO_SCHEMA": "Clip.2", "name": c.name, "source_range": range(c.in_, c.dur * speed, fps), "media_reference": reference, "effects": effects,
        "metadata": {"liemo": {"id": c.id, "asset": c.asset, "type": c.kind, "track": c.track, "start": c.start,
            "speed": speed, "effects": c.effects, "transition": c.transition, "text": c.text}}})
}

pub fn timeline(rec: &ProjectRecord) -> Value {
    let fps = rec.fps.max(1);
    let tracks: Vec<Value> = rec.tracks.iter().map(|track| {
        let mut clips: Vec<&Clip> = rec.clips.iter().filter(|c| c.track == track.id).collect();
        clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut cursor = 0.0_f64;
        let mut children = Vec::new();
        for clip in clips {
            if clip.start > cursor + 0.5 / fps as f64 {
                children.push(json!({"OTIO_SCHEMA": "Gap.1", "source_range": range(0.0, clip.start - cursor, fps)}));
            }
            children.push(item(clip, fps));
            cursor = cursor.max(clip.start + clip.dur);
        }
        json!({"OTIO_SCHEMA": "Track.1", "name": track.name, "kind": if track.kind == crate::model::types::TrackKind::Audio {"Audio"} else {"Video"},
            "children": children, "metadata": {"liemo": {"id": track.id, "hidden": track.hidden, "muted": track.muted}}})
    }).collect();
    json!({"OTIO_SCHEMA": "Timeline.1", "name": rec.name,
        "tracks": {"OTIO_SCHEMA": "Stack.1", "children": tracks},
        "metadata": {"liemo": {"project": rec.id, "fps": fps, "format": rec.format,
            "unsupported": "Liemo effects, compositing, text and overlapping clips are retained as metadata and need recreation in Cine3."}}})
}

#[cfg(test)]
mod tests {
    #[test]
    fn media_paths_are_valid_file_urls() {
        assert_eq!(super::file_url("/tmp/My Edit/clip #1.mov"), "file:///tmp/My%20Edit/clip%20%231.mov");
    }
}
