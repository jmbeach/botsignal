// Tests for LinuxPlatform notification content mapping.
//
// Verifies that the notification fields are mapped correctly:
//   title    → summary
//   message  → body
//   subtitle → prepended to body as "{subtitle}\n{message}"
//   app name → "botsignal"
//
// These tests capture what send_notification passes to notify-rust by
// inspecting a RecordingNotificationSink (or an equivalent test seam provided
// by LinuxPlatform). They will fail to compile until:
//   - `botsignal::platform` exists
//   - `LinuxPlatform` and its test-seam constructor exist
//

#[cfg(target_os = "linux")]
mod linux_notification_content_tests {
    use botsignal::platform::linux::{LinuxPlatform, SentNotification};
    use botsignal::platform::Platform;

    // -----------------------------------------------------------------------
    // cla-y7qa: Notification with subtitle — body is "subtitle\nmessage"
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-002, PLAT-LINUX-021
    #[test]
    fn send_notification_with_subtitle_combines_subtitle_and_message_in_body() {
        let platform = LinuxPlatform::new_recording();

        platform.send_notification(
            "Claude",
            Some("Session abc"),
            "Claude has a question",
            "session-1",
            Some("%42"),
            "Ghostty",
        );

        let sent: Vec<SentNotification> = platform.drain_sent_notifications();

        assert_eq!(sent.len(), 1, "exactly one notification should have been sent");

        let n = &sent[0];
        assert_eq!(
            n.summary, "Claude",
            "title should map to notification summary"
        );
        assert_eq!(
            n.body, "Session abc\nClaude has a question",
            "with subtitle, body should be '{{subtitle}}\\n{{message}}'"
        );
    }

    // -----------------------------------------------------------------------
    // cla-y7qa: Notification without subtitle — body is just "message"
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-002, PLAT-LINUX-021
    #[test]
    fn send_notification_without_subtitle_uses_message_as_body() {
        let platform = LinuxPlatform::new_recording();

        platform.send_notification(
            "Claude",
            None,
            "Claude finished",
            "session-2",
            None,
            "Ghostty",
        );

        let sent: Vec<SentNotification> = platform.drain_sent_notifications();

        assert_eq!(sent.len(), 1, "exactly one notification should have been sent");

        let n = &sent[0];
        assert_eq!(
            n.summary, "Claude",
            "title should map to notification summary"
        );
        assert_eq!(
            n.body, "Claude finished",
            "without subtitle, body should be just the message"
        );
    }

    // -----------------------------------------------------------------------
    // cla-y7qa: App name is always "botsignal"
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-001
    #[test]
    fn send_notification_sets_app_name_to_botsignal() {
        let platform = LinuxPlatform::new_recording();

        platform.send_notification(
            "Claude",
            None,
            "Test message",
            "session-3",
            None,
            "Alacritty",
        );

        let sent: Vec<SentNotification> = platform.drain_sent_notifications();

        assert_eq!(sent.len(), 1, "exactly one notification should have been sent");

        let n = &sent[0];
        assert_eq!(
            n.app_name, "botsignal",
            "notification app name must always be 'botsignal'"
        );
    }

    // -----------------------------------------------------------------------
    // cla-y7qa: title always maps to summary regardless of subtitle presence
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-001
    #[test]
    fn send_notification_title_always_maps_to_summary() {
        let platform = LinuxPlatform::new_recording();

        platform.send_notification(
            "Attention Required",
            Some("Some subtitle"),
            "Some body",
            "session-4",
            Some("%10"),
            "kitty",
        );

        let sent: Vec<SentNotification> = platform.drain_sent_notifications();

        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].summary, "Attention Required",
            "title must always become the notification summary"
        );
    }
}
