//! Click, double click and long press on the expansion board's button
//! (D1 = PA1, pressed pulls it low). `09-button-gestures` explains how
//! the timing works step by step.

use embassy_stm32::exti::ExtiInput;
use embassy_stm32::mode::Async;
use embassy_time::{Duration, Timer, with_timeout};

/// Holding the button at least this long counts as a long press
const LONG_PRESS: Duration = Duration::from_millis(600);

/// A second press within this time after letting go makes a double click
const DOUBLE_CLICK_GAP: Duration = Duration::from_millis(300);

/// How long to ignore the button after it changes, while its contacts bounce
const DEBOUNCE: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Gesture {
    Click,
    DoubleClick,
    LongPress,
}

/// Wait for the next press and work out which gesture it is
pub async fn next_gesture(button: &mut ExtiInput<'_, Async>) -> Gesture {
    button.wait_for_falling_edge().await;
    Timer::after(DEBOUNCE).await;

    // Still down when the time limit runs out: a long press
    if with_timeout(LONG_PRESS, button.wait_for_high())
        .await
        .is_err()
    {
        button.wait_for_high().await;
        Timer::after(DEBOUNCE).await;
        return Gesture::LongPress;
    }
    Timer::after(DEBOUNCE).await;

    // A short press: a second one soon after makes a double click
    match with_timeout(DOUBLE_CLICK_GAP, button.wait_for_falling_edge()).await {
        Ok(()) => {
            button.wait_for_high().await;
            Timer::after(DEBOUNCE).await;
            Gesture::DoubleClick
        }
        Err(_) => Gesture::Click,
    }
}
