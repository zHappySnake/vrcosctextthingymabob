//! Background thread that drives OSC output. Runs independently of the UI so it keeps
//! working while the window is minimized or hidden behind VR.

use crate::model::Shared;
use crate::{osc, template};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn spawn(shared: Arc<Mutex<Shared>>) {
    std::thread::Builder::new()
        .name("osc-engine".into())
        .spawn(move || run(shared))
        .expect("spawn engine thread");
}

fn run(shared: Arc<Mutex<Shared>>) {
    let sender = match osc::Sender::new() {
        Ok(s) => s,
        Err(e) => {
            shared.lock().unwrap().status.error = Some(format!("socket: {e}"));
            return;
        }
    };

    let mut last_text: Option<String> = None;
    let mut last_at: Option<Instant> = None;
    let mut was_active = false;

    loop {
        std::thread::sleep(Duration::from_millis(100));

        let (template_text, settings, active) = {
            let s = shared.lock().unwrap();
            let pos = s.playback.position(s.project.length);
            let text = s.project.clip_at(pos).map(|c| c.text.clone());
            (text, s.settings.clone(), s.settings.enabled && s.playback.playing)
        };

        // Clear the bubble once when stopping or disabling.
        if !active {
            if was_active {
                let res = sender.chatbox(&settings.target(), "", false);
                record(&shared, res, String::new());
                last_text = None;
                last_at = None;
            }
            was_active = false;
            continue;
        }
        was_active = true;

        let text = template_text
            .map(|t| template::clamp_to_chatbox(&template::render(&t)))
            .unwrap_or_default();

        let since = last_at.map(|t| t.elapsed().as_secs_f64()).unwrap_or(f64::INFINITY);
        let changed = last_text.as_deref() != Some(text.as_str());
        let due_keepalive = !text.is_empty() && since >= settings.keepalive;

        if (changed || due_keepalive) && since >= settings.min_interval {
            let notify = changed && settings.notify_sound && !text.is_empty();
            let res = sender.chatbox(&settings.target(), &text, notify);
            record(&shared, res, text.clone());
            last_text = Some(text);
            last_at = Some(Instant::now());
        }
    }
}

fn record(shared: &Arc<Mutex<Shared>>, res: std::io::Result<()>, text: String) {
    let mut s = shared.lock().unwrap();
    match res {
        Ok(()) => {
            s.status.error = None;
            s.status.last_sent = Some(text);
            s.status.last_sent_at = Some(Instant::now());
        }
        Err(e) => s.status.error = Some(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;

    /// Plays a clip against a stand-in for VRChat, then pauses.
    #[test]
    fn sends_the_clip_and_clears_on_pause() {
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        vrchat.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let receive = || {
            let mut buf = [0; 512];
            let n = vrchat.recv(&mut buf).unwrap();
            buf[..n].to_vec()
        };
        let message = |text| osc::encode("/chatbox/input", &[osc::Arg::Str(text), osc::Arg::Bool(true), osc::Arg::Bool(false)]);

        let mut s = Shared::default();
        s.settings.port = vrchat.local_addr().unwrap().port();
        s.project.clips.clear();
        s.project.add_clip(0.0, 30.0, "hello".into());
        s.playback.set_playing(true, 30.0);
        let shared = Arc::new(Mutex::new(s));
        spawn(shared.clone());

        assert_eq!(receive(), message("hello"));
        shared.lock().unwrap().playback.set_playing(false, 30.0);
        assert_eq!(receive(), message(""));
    }
}
