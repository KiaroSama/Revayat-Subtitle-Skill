#![forbid(unsafe_code)]

#[test]
fn public_vad_does_not_panic_when_global_cancel_is_active() {
    subsync_rs::request_cancel();
    let samples = vec![100_i16; 16_000 * 25];
    let result = subsync_rs::vad::extract_speech_activity(&samples, 16_000, 10);
    assert_eq!(result.duration_ms, 25_000);
    assert_eq!(result.probability.len(), 2500);
    subsync_rs::reset_cancel();
}
