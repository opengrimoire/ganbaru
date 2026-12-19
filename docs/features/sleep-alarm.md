# Sleep alarm

**Planned.** Sleep alarm is a mobile feature for dependable wake-up delivery. It can lead into the morning diary, Music, and morning distraction rules, each optional.

## Platform boundary

The alarm belongs on the phone that likely stays near the user overnight. Desktop does not require the user to leave a computer running for this feature.

Before implementation, the Android design needs a native contract for alarm, notification, audio, reboot, permission, and exact delivery. The feature stays useful with graceful fallback when exact alarm access is unavailable. It never bypasses system silent or Do Not Disturb policy without explicit platform support and user control.

## Morning flow

1. A native alarm delivers at the configured time.
2. The user snoozes or dismisses it through explicit controls.
3. Dismissal can open the optional [morning diary](diary.md).
4. An optional wake-up [Music](music/README.md) assignment can start.
5. Planned [morning distraction rules](distractions/rules-and-activation.md) can activate.

Each follow-up has its own setting. Dismissing an alarm never forces diary disclosure, Music, or blocker activation that the user did not enable.

## Evening flow

Setting the next alarm can offer the optional evening diary and a neutral wind-down review. The alarm stays saved even if the user skips the diary.

## Sleep-window estimate

Alarm configuration time is not bedtime and must not carry a sleep duration label. The feature can record:

- Explicit intended bedtime or sleep-window start.
- Alarm time.
- Snooze and dismissal time.
- Optional user correction and self-reported sleep quality.

The interval from intended bedtime to dismissal is a rough sleep-window estimate, not measured sleep. It does not know sleep onset, wake periods, or sleep quality. UI and AI context must keep that distinction.

## Privacy

Sleep intent and diary data are private personal information. Project participants, reports, channels, and agents never receive them through project access. An explicit personal planning action can use a coarse derived capacity signal after it shows what goes to the selected provider.
