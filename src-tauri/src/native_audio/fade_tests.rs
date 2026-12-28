use super::headless::{
    append_radio, apply_edit, auto_fade, cast_toggle, insert_edit, jump_target, read_saved,
    remote_view, QueueEdit,
};

#[test]
fn saved_counters_come_apart_from_the_plan_and_a_cut_off_file_is_an_empty_state() {
    use serde_json::{json, Value};
    let p = std::env::temp_dir().join(format!("zenith-state-{}.json", std::process::id()));
    let full = json!({ "plan": { "index": 2 }, "progress": 41.5, "ext": { "plays": 3 } });
    std::fs::write(&p, full.to_string()).unwrap();
    let rest = json!({ "plan": { "index": 2 }, "progress": 41.5 });
    assert_eq!(read_saved(&p), (rest, Some(json!({ "plays": 3 }))));
    let text = full.to_string();
    let half = &text[..text.len() / 2];
    std::fs::write(&p, half).unwrap();
    assert_eq!(read_saved(&p), (Value::Null, None));
    let aside = p.with_extension("json.broken");
    assert!(!p.exists());
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), half);
    std::fs::remove_file(&aside).unwrap();
    assert_eq!(read_saved(&p), (Value::Null, None));
}

#[test]
fn a_phone_add_extends_a_restored_queue_instead_of_replacing_it() {
    use serde_json::{json, Value};
    let ids = |p: &Value| -> Vec<String> {
        p["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    };
    let mut plan = json!({ "queue": [{"id": "a"}, {"id": "b"}, {"id": "c"}], "index": 1 });
    let mut rev = 4;
    for (id, next) in [("x", false), ("z", false), ("y", true)] {
        let e = insert_edit(&plan, rev, json!({"id": id, "added": true}), next);
        assert!(apply_edit(&mut plan, &mut rev, e).is_ok());
    }
    assert_eq!(ids(&plan), ["a", "b", "y", "x", "z", "c"]);
    assert_eq!(plan["index"], 1);

    let (mut empty, mut rev) = (Value::Null, 0);
    let e = insert_edit(&empty, rev, json!({"id": "z"}), true);
    assert!(apply_edit(&mut empty, &mut rev, e).is_ok());
    assert_eq!(
        (ids(&empty), empty["index"].as_u64()),
        (vec!["z".into()], Some(0))
    );
}

#[test]
fn play_on_a_tv_that_finished_loads_the_track_again() {
    assert_eq!(cast_toggle("PLAYING"), "pause");
    assert_eq!(cast_toggle("BUFFERING"), "pause");
    assert_eq!(cast_toggle("PAUSED"), "play");
    // po FINISHED albo błędzie odbiornik odrzuca PLAY, bo nie ma już sesji multimediów
    assert_eq!(cast_toggle("IDLE"), "load");
    assert_eq!(cast_toggle(""), "load");
}

#[test]
fn radio_appends_only_new_songs_and_only_to_the_queue_it_was_asked_for() {
    use serde_json::json;
    let mut plan = json!({ "queue": [{"id": "a"}, {"id": "b"}], "index": 1 });
    let mut rev = 3;
    let more = vec![json!({"id": "a"}), json!({"id": "c"}), json!({"id": "d"})];
    assert_eq!(
        append_radio(&mut plan, &mut rev, "b", more.clone()),
        Some((2, true))
    );
    assert_eq!(plan["queue"].as_array().unwrap().len(), 4);
    assert_eq!(
        (plan["queue"][2]["id"].as_str(), rev, plan["index"].as_u64()),
        (Some("c"), 4, Some(1))
    );
    assert_eq!(plan["queue"][2]["similar"], true);
    assert_eq!(
        append_radio(&mut plan, &mut rev, "gone", more.clone()),
        None
    );
    assert_eq!(append_radio(&mut plan, &mut rev, "b", more), None);
    assert_eq!(rev, 4);
}

#[test]
fn the_phone_sees_a_300_track_window_around_the_current_song_and_jumps_by_id() {
    use serde_json::json;
    let q: Vec<_> = (0..400)
        .map(|i| json!({"id": format!("t{i}"), "title": "x", "cover": "s", "coverLarge": "L"}))
        .collect();
    let v = remote_view(&json!({ "queue": q, "index": 360, "shuffle": true }));
    assert!(v.to_string().starts_with(r#"{"type":"state""#));
    assert_eq!(
        (v["queueOffset"].as_u64(), v["queueIndex"].as_u64()),
        (Some(100), Some(360))
    );
    assert_eq!(v["queue"].as_array().unwrap().len(), 300);
    assert_eq!(
        (v["track"]["id"].as_str(), v["track"]["cover"].as_str()),
        (Some("t360"), Some("L"))
    );
    assert_eq!(v["queue"][0]["cover"], "s");
    assert!(remote_view(&json!({}))["track"].is_null());

    assert_eq!(jump_target(&q, Some(5), Some("t5")), Some(5));
    assert_eq!(jump_target(&q, Some(5), Some("t9")), Some(9));
    assert_eq!(jump_target(&q, Some(5), Some("gone")), None);
    assert_eq!(jump_target(&q, Some(400), None), None);
}

#[test]
fn queue_edits_splice_shift_the_current_track_and_reject_stale_bases() {
    use serde_json::{json, Value};
    let t = |id: &str| json!({"id": id});
    let ids = |p: &Value| -> Vec<String> {
        p["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    };
    let edit = |base, full, start, delete, insert: Vec<Value>, index| QueueEdit {
        base,
        full,
        start,
        delete,
        insert,
        index,
    };
    let index = |p: &Value| p["index"].as_u64().unwrap() as usize;
    let (mut plan, mut rev) = (Value::Null, 0u64);
    assert_eq!(
        apply_edit(
            &mut plan,
            &mut rev,
            edit(9, true, 0, 0, vec![t("a"), t("b"), t("c")], Some(1))
        ),
        Ok((1, true))
    );
    assert_eq!(ids(&plan), ["a", "b", "c"]);
    // dwa utwory wstawione przed bieżącym przesuwają go o dwa
    assert_eq!(
        apply_edit(
            &mut plan,
            &mut rev,
            edit(1, false, 0, 0, vec![t("x"), t("y")], None)
        ),
        Ok((2, true))
    );
    assert_eq!(
        (ids(&plan), index(&plan)),
        (
            vec!["x".into(), "y".into(), "a".into(), "b".into(), "c".into()],
            3
        )
    );
    // dopisanie na końcu nie rusza bieżącego, więc przygotowane przejście zostaje
    assert_eq!(
        apply_edit(
            &mut plan,
            &mut rev,
            edit(2, false, 5, 0, vec![t("z")], None)
        ),
        Ok((3, true))
    );
    assert_eq!(index(&plan), 3);
    // sam skok nie zmienia wersji listy
    assert_eq!(
        apply_edit(&mut plan, &mut rev, edit(3, false, 0, 0, vec![], Some(5))),
        Ok((3, true))
    );
    assert_eq!(
        apply_edit(&mut plan, &mut rev, edit(3, false, 0, 0, vec![], None)),
        Ok((3, false))
    );
    // stara baza: okno musi wysłać całość
    assert_eq!(
        apply_edit(&mut plan, &mut rev, edit(1, false, 0, 1, vec![], None)),
        Err(3)
    );
    assert_eq!(ids(&plan).len(), 6);
    // usunięcie bieżącego zostawia indeks w zakresie
    assert_eq!(
        apply_edit(&mut plan, &mut rev, edit(3, false, 4, 99, vec![], None)),
        Ok((4, true))
    );
    assert_eq!((ids(&plan).len(), index(&plan)), (4, 3));
}

#[test]
fn crossfade_starts_inside_the_window_and_takes_the_rest() {
    assert_eq!(auto_fade(6.0, false, 7.0), None);
    assert_eq!(auto_fade(6.0, false, 5.0), Some(5.0));
    assert_eq!(auto_fade(6.0, false, 0.6), Some(1.0));
    assert_eq!(auto_fade(6.0, false, 0.3), None);
    assert_eq!(auto_fade(0.0, false, 2.0), None);
}

#[test]
fn short_tracks_keep_most_of_their_time_at_full_volume() {
    use super::headless::fade_cap;
    assert_eq!(fade_cap(6.0, 200.0, Some(180.0)), 6.0);
    assert_eq!(fade_cap(12.0, 20.0, None), 5.0);
    assert_eq!(fade_cap(12.0, 200.0, Some(8.0)), 2.0);
    assert_eq!(
        fade_cap(6.0, 200.0, Some(0.0)),
        6.0,
        "unknown length is not zero"
    );
    assert_eq!(fade_cap(0.0, 200.0, None), 0.0);
    assert_eq!(auto_fade(fade_cap(12.0, 8.0, None), false, 5.0), None);
    assert_eq!(auto_fade(fade_cap(12.0, 8.0, None), false, 1.5), Some(1.5));
}

#[test]
fn fade_never_outlasts_the_outgoing_track() {
    use super::fade_len;
    assert_eq!(fade_len(6.0, Some(f64::INFINITY)), 6.0);
    assert_eq!(
        fade_len(6.0, Some(2.5)),
        2.5,
        "late start fits what is left"
    );
    assert_eq!(fade_len(1.0, Some(0.6)), 0.6);
    assert_eq!(fade_len(6.0, Some(0.02)), 0.18, "still a ramp, no click");
    assert_eq!(fade_len(6.0, None), 0.18, "after silence no slow creep in");
}

#[test]
fn trim_tails_switch_comes_from_the_window() {
    let cmd: super::Cmd =
        serde_json::from_value(serde_json::json!({ "op": "trimTails", "on": true })).unwrap();
    assert!(matches!(
        cmd,
        super::Cmd::TrimTails {
            on: true,
            db: -45.0
        }
    ));
}

#[test]
fn gapless_album_stitches_at_the_very_end() {
    assert_eq!(auto_fade(6.0, true, 5.0), None);
    assert_eq!(auto_fade(0.0, true, 0.5), Some(0.08));
    assert_eq!(auto_fade(0.0, true, 0.01), None);
}

#[test]
fn with_crossfade_only_an_album_in_order_plays_without_a_fade() {
    use super::headless::stitched;
    use serde_json::json;
    let mut p = json!({ "queue": [
        { "album": "You Suffer", "albumId": "MPREb_1" },
        { "album": "You Suffer", "albumId": "MPREb_1" },
        { "album": "FUTURE PAST", "albumId": "MPREb_2" },
        { "title": "no album data" },
        { "album": "" },
    ] });
    assert!(stitched(&p, 0, 1));
    assert!(!stitched(&p, 1, 2));
    assert!(
        !stitched(&p, 2, 3) && !stitched(&p, 3, 4),
        "unknown albums get a crossfade"
    );
    assert!(stitched(&p, 3, 3), "a repeat has no gap");
    p["shuffle"] = json!(true);
    assert!(!stitched(&p, 0, 1), "a shuffled album is not an album");
}

#[test]
fn a_skip_fades_as_long_as_chosen_but_never_longer_than_the_crossfade() {
    use super::headless::skip_fade;
    use serde_json::json;
    assert_eq!(skip_fade(&json!({})), 0.0);
    assert_eq!(skip_fade(&json!({ "crossfade": 6.0 })), 1.2);
    assert_eq!(
        skip_fade(&json!({ "crossfade": 6.0, "crossfadeSkip": 0.0 })),
        0.0
    );
    assert_eq!(
        skip_fade(&json!({ "crossfade": 3.0, "crossfadeSkip": 99.0 })),
        3.0
    );
}

#[test]
fn a_stream_that_breaks_while_paused_does_not_ask_to_be_rescued() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut d = super::Deck::new(tx, Default::default());
    assert!(!super::decks::fail(&mut d));
    (d.errored, d.want_play) = (false, true);
    assert!(super::decks::fail(&mut d));
    assert!(d.errored && !d.want_play);
}
