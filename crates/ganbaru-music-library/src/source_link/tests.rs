use super::*;
use serde_json::json;

const VIDEO: &str = "abcDEF_1234";
const TRACK: &str = "4uLU6hMCjMI75M1A2tKUQC";
const PLAYLIST: &str = "5kQz7WmVb2TnRx9LpGc3Yd";

fn video(video_id: &str) -> MusicLinkSource {
    MusicLinkSource::YouTubeVideo {
        video_id: video_id.to_string(),
        start_ms: None,
        end_ms: None,
    }
}

fn playlist(playlist_id: &str, video_id: Option<&str>) -> MusicLinkSource {
    MusicLinkSource::YouTubePlaylist {
        playlist_id: playlist_id.to_string(),
        video_id: video_id.map(str::to_string),
        start_ms: None,
        end_ms: None,
    }
}

#[test]
fn every_address_form_of_a_video_gives_the_video() {
    for input in [
        "https://www.youtube.com/watch?v=abcDEF_1234",
        "https://youtube.com/watch?v=abcDEF_1234",
        "https://m.youtube.com/watch?v=abcDEF_1234",
        "https://music.youtube.com/watch?v=abcDEF_1234&si=shareToken",
        "https://WWW.YouTube.com/watch?v=abcDEF_1234",
        "https://youtu.be/abcDEF_1234",
        "https://www.youtu.be/abcDEF_1234?si=shareToken",
        "https://www.youtube-nocookie.com/embed/abcDEF_1234",
        "https://www.youtube.com/shorts/abcDEF_1234",
        "https://www.youtube.com/live/abcDEF_1234/",
        "https://www.youtube.com/watch?v=abcDEF_1234&list=",
        "  https://youtu.be/abcDEF_1234\n",
        "youtu.be/abcDEF_1234",
        "www.youtube.com/watch?v=abcDEF_1234",
    ] {
        assert_eq!(read_music_link(input), Ok(video(VIDEO)), "{input}");
    }
}

#[test]
fn a_playlist_link_gives_the_playlist_and_the_video_it_opens_at() {
    for (input, expected) in [
        (
            "https://music.youtube.com/playlist?list=PL1234567890",
            playlist("PL1234567890", None),
        ),
        (
            "https://www.youtube.com/playlist?list=PLabcdef12345",
            playlist("PLabcdef12345", None),
        ),
        (
            "https://music.youtube.com/watch?v=abcDEF_1234&list=PLabcdef",
            playlist("PLabcdef", Some(VIDEO)),
        ),
        (
            "https://www.youtube.com/watch?v=&list=PLabcdef",
            playlist("PLabcdef", None),
        ),
    ] {
        assert_eq!(read_music_link(input), Ok(expected), "{input}");
    }
}

#[test]
fn a_song_of_an_automatic_list_gives_only_the_song() {
    for list in [
        "RDAMVMabcDEF_1234",
        "RDMMabcDEF_1234",
        "RDabcDEF_1234",
        "RDEMabcdef",
    ] {
        let input = format!("https://music.youtube.com/watch?v={VIDEO}&list={list}");
        assert_eq!(read_music_link(&input), Ok(video(VIDEO)), "{list}");
    }
    for list in ["RDCLAK5uy_abcdef", "OLAK5uy_abcdef"] {
        let input = format!("https://music.youtube.com/watch?v={VIDEO}&list={list}");
        assert_eq!(
            read_music_link(&input),
            Ok(playlist(list, Some(VIDEO))),
            "{list}"
        );
    }
    assert_eq!(
        read_music_link("https://www.youtube.com/playlist?list=RDMMabcDEF_1234"),
        Ok(playlist("RDMMabcDEF_1234", None))
    );
}

#[test]
fn a_youtube_link_without_a_usable_id_says_what_is_wrong() {
    let long_id = "a".repeat(65);
    for (input, error) in [
        (
            "https://www.youtube.com/watch?v=bad!".to_string(),
            MusicLinkError::InvalidYoutubeVideo,
        ),
        (
            format!("https://youtu.be/{long_id}"),
            MusicLinkError::InvalidYoutubeVideo,
        ),
        (
            "https://www.youtube.com/watch?v=abcDEF_1234&list=bad!".to_string(),
            MusicLinkError::InvalidYoutubePlaylist,
        ),
        (
            "https://www.youtube.com/".to_string(),
            MusicLinkError::MissingYoutubeId,
        ),
        (
            "https://www.youtube.com/shorts".to_string(),
            MusicLinkError::MissingYoutubeId,
        ),
        (
            "https://www.youtube.com/@channel".to_string(),
            MusicLinkError::MissingYoutubeId,
        ),
    ] {
        assert_eq!(read_music_link(&input), Err(error), "{input}");
    }
}

#[test]
fn a_video_link_keeps_the_part_that_it_plays() {
    for (query, start_ms, end_ms) in [
        ("t=1m20s", Some(80_000), None),
        ("start=42", Some(42_000), None),
        ("time_continue=7&end=90.5", Some(7_000), Some(90_500)),
        (
            "start=10&t=20&end=30&end_seconds=40",
            Some(10_000),
            Some(30_000),
        ),
        ("start=&t=20", None, None),
    ] {
        assert_eq!(
            read_music_link(&format!("https://youtu.be/{VIDEO}?{query}")),
            Ok(MusicLinkSource::YouTubeVideo {
                video_id: VIDEO.to_string(),
                start_ms,
                end_ms,
            }),
            "{query}"
        );
    }
}

#[test]
fn times_are_read_as_seconds_colons_and_units() {
    for (text, expected) in [
        ("90", Some(90_000)),
        ("1.5", Some(1_500)),
        ("1h2m3s", Some(3_723_000)),
        ("1M 20S", Some(80_000)),
        ("02:03", Some(123_000)),
        ("01:02:03", Some(3_723_000)),
        ("soon", None),
        ("1x2m", None),
        ("1 2m", None),
        ("-5", None),
        ("1e3", None),
        ("1:2:3:4", None),
        ("99999999999999999999", None),
        ("", None),
        ("  ", None),
    ] {
        assert_eq!(timestamp_ms(text), expected, "{text}");
    }
}

#[test]
fn every_address_form_of_a_spotify_song_and_playlist_is_read() {
    for input in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=abc",
        "https://open.spotify.com/intl-es/track/4uLU6hMCjMI75M1A2tKUQC",
        "https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC/",
        "https://www.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
    ] {
        assert_eq!(
            read_music_link(input),
            Ok(MusicLinkSource::SpotifyTrack {
                track_id: TRACK.to_string()
            }),
            "{input}"
        );
    }
    for input in [
        "https://open.spotify.com/playlist/5kQz7WmVb2TnRx9LpGc3Yd?si=abc",
        "https://open.spotify.com/user/someone/playlist/5kQz7WmVb2TnRx9LpGc3Yd",
        "spotify:playlist:5kQz7WmVb2TnRx9LpGc3Yd",
        "spotify:user:someone:playlist:5kQz7WmVb2TnRx9LpGc3Yd",
    ] {
        assert_eq!(
            read_music_link(input),
            Ok(MusicLinkSource::SpotifyPlaylist {
                playlist_id: PLAYLIST.to_string()
            }),
            "{input}"
        );
    }
}

#[test]
fn a_spotify_short_link_gives_its_code() {
    for input in [
        "https://spotify.link/hRkBrwub9xb",
        "https://spotify.link/hRkBrwub9xb/?_p=abc",
    ] {
        assert_eq!(
            read_music_link(input),
            Ok(MusicLinkSource::SpotifyShortLink {
                code: "hRkBrwub9xb".to_string()
            }),
            "{input}"
        );
    }
}

#[test]
fn other_spotify_pages_are_neither_a_song_nor_a_playlist() {
    for input in [
        "https://open.spotify.com/album/4uLU6hMCjMI75M1A2tKUQC",
        "https://open.spotify.com/artist/4PTG3Z6ehGkBFwjybzWkR8",
        "https://open.spotify.com/track/short",
        "https://open.spotify.com/",
        "https://spotify.link/",
        "https://spotify.link/some/path",
        "spotify:artist:4uLU6hMCjMI75M1A2tKUQC",
    ] {
        assert_eq!(
            read_music_link(input),
            Err(MusicLinkError::UnsupportedSpotifyLink),
            "{input}"
        );
    }
}

#[test]
fn text_that_is_no_link_of_a_service_is_unsupported() {
    for input in [
        "",
        "   ",
        "music",
        "https://example.com/file.mp3",
        "https://open.spotify.com.example.org/track/4uLU6hMCjMI75M1A2tKUQC",
        "https://notyoutube.com/watch?v=abcDEF_1234",
        "/home/person/Music/focus.flac",
        "/youtu.be/abcDEF_1234",
        r"C:\Music\focus.flac",
        "file:///home/person/Music/focus.flac",
    ] {
        assert_eq!(
            read_music_link(input),
            Err(MusicLinkError::Unsupported),
            "{input}"
        );
    }
}

#[test]
fn a_playlist_file_line_gives_one_song_or_video() {
    for (input, expected) in [
        (
            "youtu.be/abcDEF_1234",
            Some(LinkedMedia::YouTubeVideo(VIDEO.to_string())),
        ),
        (
            "https://music.youtube.com/watch?v=abcDEF_1234&list=PLabcdef",
            Some(LinkedMedia::YouTubeVideo(VIDEO.to_string())),
        ),
        (
            "https://www.youtube.com/watch?v=abcDEF_1234&list=bad!",
            Some(LinkedMedia::YouTubeVideo(VIDEO.to_string())),
        ),
        (
            "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
            Some(LinkedMedia::SpotifyTrack(TRACK.to_string())),
        ),
        ("https://www.youtube.com/playlist?list=PLabcdef", None),
        (
            "https://open.spotify.com/playlist/5kQz7WmVb2TnRx9LpGc3Yd",
            None,
        ),
        ("https://spotify.link/hRkBrwub9xb", None),
        ("https://youtu.be/short", None),
        ("Album/Rain.flac", None),
    ] {
        assert_eq!(linked_media(input), expected, "{input}");
    }
}

#[test]
fn the_answer_has_the_shape_that_the_interface_reads() {
    let answer = |input: &str| {
        serde_json::to_value(MusicLinkReading::from(read_music_link(input)))
            .expect("serialize the answer")
    };
    assert_eq!(
        answer("https://youtu.be/abcDEF_1234?t=5"),
        json!({
            "source": { "kind": "youtube-video", "videoId": VIDEO, "startMs": 5_000, "endMs": null },
            "error": null
        })
    );
    assert_eq!(
        answer("https://youtube.com/playlist?list=PLabcdef"),
        json!({
            "source": {
                "kind": "youtube-playlist", "playlistId": "PLabcdef", "videoId": null,
                "startMs": null, "endMs": null
            },
            "error": null
        })
    );
    assert_eq!(
        answer("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
        json!({ "source": { "kind": "spotify-track", "trackId": TRACK }, "error": null })
    );
    assert_eq!(
        answer("spotify:playlist:5kQz7WmVb2TnRx9LpGc3Yd"),
        json!({ "source": { "kind": "spotify-playlist", "playlistId": PLAYLIST }, "error": null })
    );
    assert_eq!(
        answer("https://spotify.link/hRkBrwub9xb"),
        json!({ "source": { "kind": "spotify-short-link", "code": "hRkBrwub9xb" }, "error": null })
    );
    for (input, error) in [
        ("music", "unsupported"),
        ("https://youtu.be/bad!", "invalid-youtube-video"),
        (
            "https://youtube.com/playlist?list=bad!",
            "invalid-youtube-playlist",
        ),
        ("https://youtube.com/", "missing-youtube-id"),
        ("https://spotify.link/", "unsupported-spotify-link"),
    ] {
        assert_eq!(answer(input), json!({ "source": null, "error": error }));
    }
}
