use llama_queue::sched::*;
use std::collections::HashMap;

const MAIN: &str = "qwen4-35b-a3b";
const UNC: &str = "qwen4-35b-a3b-uncensored";
const FLASH: &str = "qwen3.8-flash-next";
const A: u64 = 1;
const B: u64 = 2;
const C: u64 = 3;
const I: Class = Class::Interactive;
const BG: Class = Class::Background;

fn sched() -> Sched {
    let slots = HashMap::from([(MAIN.to_string(), 3), (UNC.to_string(), 3), (FLASH.to_string(), 1)]);
    Sched::new(Config::default(), slots, Some(MAIN.to_string()))
}

#[test]
fn defaults_are_the_owner_decisions() {
    let c = Config::default();
    assert_eq!((c.max_wait_s, c.user_cap, c.background_reserve), (300.0, 2, 1));
}

#[test]
fn fills_the_slots_then_waits() {
    let mut s = sched();
    let ids: Vec<_> = (0..4).map(|i| s.enqueue(MAIN, i + 10, I, 0.0)).collect();
    assert_eq!(s.admit(0.0), ids[..3].to_vec());
    assert_eq!(s.counts(), Counts { running: 3, waiting: 1 });
    s.finish(ids[0], 5.0);
    assert_eq!(s.admit(5.0), vec![ids[3]]);
}

#[test]
fn one_user_alone_may_use_every_slot() {
    let mut s = sched();
    for _ in 0..5 {
        s.enqueue(MAIN, A, I, 0.0);
    }
    assert_eq!(s.admit(0.0).len(), 3);
}

/// Pass criterion: 2 users with 5 requests each alternate.
#[test]
fn two_users_with_five_requests_each_alternate() {
    let mut s = sched();
    let mut owner = HashMap::new();
    for u in [A, B] {
        for _ in 0..5 {
            owner.insert(s.enqueue(MAIN, u, I, 0.0), u);
        }
    }
    let mut order = vec![];
    let mut t = 0.0;
    let mut running = std::collections::VecDeque::new();
    loop {
        for id in s.admit(t) {
            order.push(owner[&id]);
            running.push_back(id);
        }
        let Some(done) = running.pop_front() else { break };
        t += 1.0;
        s.finish(done, t);
    }
    assert_eq!(order, vec![A, B, A, B, A, B, A, B, A, B]);
}

#[test]
fn a_user_holds_at_most_two_slots_while_others_wait() {
    let mut s = sched();
    let a1 = s.enqueue(MAIN, A, I, 0.0);
    let a2 = s.enqueue(MAIN, A, I, 0.0);
    assert_eq!(s.admit(0.0), vec![a1, a2]);
    let b1 = s.enqueue(MAIN, B, I, 1.0);
    assert_eq!(s.admit(1.0), vec![b1]);
    s.finish(b1, 2.0);
    // A was served less recently than B, but already holds 2 of 3 slots while B waits
    let a3 = s.enqueue(MAIN, A, I, 2.0);
    let b2 = s.enqueue(MAIN, B, I, 2.0);
    assert_eq!(s.admit(2.0), vec![b2]);
    s.finish(a1, 3.0);
    assert_eq!(s.admit(3.0), vec![a3]);
}

#[test]
fn round_robin_over_three_users() {
    let mut s = sched();
    let mut owner = HashMap::new();
    for u in [A, A, A, B, C] {
        owner.insert(s.enqueue(MAIN, u, I, 0.0), u);
    }
    let got: Vec<_> = s.admit(0.0).iter().map(|id| owner[id]).collect();
    assert_eq!(got, vec![A, B, C]);
}

#[test]
fn idle_model_switches_at_once_to_a_waiting_model() {
    let mut s = sched();
    let m = s.enqueue(MAIN, A, I, 0.0);
    assert_eq!(s.admit(0.0), vec![m]);
    let u = s.enqueue(UNC, B, I, 1.0);
    assert!(s.admit(1.0).is_empty(), "never sent while the other model still answers");
    s.finish(m, 2.0);
    assert_eq!(s.admit(2.0), vec![u]);
    assert_eq!(s.current(), Some(UNC));
}

#[test]
fn loaded_model_keeps_batching_until_the_max_wait() {
    let mut s = sched();
    let m1 = s.enqueue(MAIN, A, I, 0.0);
    s.admit(0.0);
    let u = s.enqueue(UNC, B, I, 1.0);
    let m2 = s.enqueue(MAIN, C, I, 2.0);
    assert_eq!(s.admit(2.0), vec![m2], "free slot on the loaded model: no switch for one waiting request yet");
    let m3 = s.enqueue(MAIN, C, I, 300.0);
    // uncensored waited 300 s: no new main requests, the running ones finish, then the switch
    assert!(s.admit(301.0).is_empty());
    s.finish(m1, 302.0);
    assert!(s.admit(302.0).is_empty());
    s.finish(m2, 303.0);
    assert_eq!(s.admit(303.0), vec![u]);
    s.finish(u, 310.0);
    assert_eq!(s.admit(310.0), vec![m3]);
}

#[test]
fn longest_waiting_model_goes_next() {
    let mut s = sched();
    let m = s.enqueue(MAIN, A, I, 0.0);
    s.admit(0.0);
    let f = s.enqueue(FLASH, B, I, 1.0);
    let u = s.enqueue(UNC, C, I, 2.0);
    s.finish(m, 3.0);
    assert_eq!(s.admit(3.0), vec![f]);
    s.finish(f, 4.0);
    assert_eq!(s.admit(4.0), vec![u]);
}

/// Pass criterion: an uncensored request while main is permanently busy is answered within the max wait.
#[test]
fn no_starvation_while_main_is_permanently_busy() {
    let mut s = sched();
    let mut running: Vec<(u64, f64)> = vec![];
    let mut users = 100;
    for _ in 0..3 {
        users += 1;
        s.enqueue(MAIN, users, I, 0.0);
    }
    let unc = s.enqueue(UNC, A, I, 10.0);
    let mut started = None;
    let mut t = 0.0;
    while t < 2000.0 {
        for id in s.admit(t) {
            if id == unc {
                started = Some(t);
            }
            running.push((id, t));
        }
        if started.is_some() {
            break;
        }
        // every request answers in 20 s, and each finished one is replaced by a new main request at once
        t += 1.0;
        let (done, keep): (Vec<_>, Vec<_>) = running.into_iter().partition(|(_, st)| t - st >= 20.0);
        running = keep;
        for (id, _) in done {
            s.finish(id, t);
            users += 1;
            s.enqueue(MAIN, users, I, t);
        }
    }
    let started = started.expect("uncensored never started");
    assert!(started <= 10.0 + 300.0 + 20.0, "started at {started}");
    assert!(started >= 10.0 + 300.0, "main kept batching before the max wait: {started}");
}

#[test]
fn background_waits_while_a_chat_waits() {
    let mut s = sched();
    let ids: Vec<_> = (0..3).map(|i| s.enqueue(MAIN, i + 10, I, 0.0)).collect();
    s.admit(0.0);
    let bg = s.enqueue(MAIN, B, BG, 1.0);
    let chat = s.enqueue(MAIN, A, I, 2.0);
    s.finish(ids[0], 3.0);
    assert_eq!(s.admit(3.0), vec![chat], "the older background request waits for the chat");
    s.finish(ids[1], 4.0);
    assert_eq!(s.admit(4.0), vec![bg]);
}

/// Pass criterion: a background job never blocks a chat.
#[test]
fn background_never_takes_the_last_slot() {
    let mut s = sched();
    let bgs: Vec<_> = (0..5).map(|_| s.enqueue(MAIN, B, BG, 0.0)).collect();
    assert_eq!(s.admit(0.0), bgs[..2].to_vec());
    let chat = s.enqueue(MAIN, A, I, 1.0);
    assert_eq!(s.admit(1.0), vec![chat], "a chat gets the kept slot at once");
}

#[test]
fn single_slot_model_still_serves_background() {
    let slots = HashMap::from([(FLASH.to_string(), 1)]);
    let mut s = Sched::new(Config::default(), slots, Some(FLASH.to_string()));
    let bg = s.enqueue(FLASH, B, BG, 0.0);
    assert_eq!(s.admit(0.0), vec![bg]);
}

#[test]
fn chat_for_another_model_stops_background_at_once() {
    let mut s = sched();
    s.enqueue(FLASH, B, BG, 0.0);
    let bg1 = s.admit(0.0)[0];
    assert_eq!(s.current(), Some(FLASH));
    s.enqueue(FLASH, B, BG, 0.5);
    let chat = s.enqueue(MAIN, A, I, 1.0);
    s.finish(bg1, 2.0);
    assert_eq!(s.admit(2.0), vec![chat], "no max wait for a chat behind background work");
}

#[test]
fn cancel_leaves_the_queue_and_finish_frees_the_slot() {
    let mut s = sched();
    let ids: Vec<_> = (0..4).map(|_| s.enqueue(MAIN, A, I, 0.0)).collect();
    s.admit(0.0);
    s.cancel(ids[3]);
    assert_eq!(s.counts(), Counts { running: 3, waiting: 0 });
    s.finish(ids[0], 1.0);
    assert_eq!(s.counts(), Counts { running: 2, waiting: 0 });
    s.finish(ids[0], 1.0);
    s.cancel(999);
    assert_eq!(s.counts(), Counts { running: 2, waiting: 0 });
}

#[test]
fn unknown_model_has_one_slot() {
    let mut s = sched();
    let x = s.enqueue("other", A, I, 0.0);
    s.enqueue("other", A, I, 0.0);
    let m = s.enqueue(MAIN, A, I, 0.0);
    assert_eq!(s.admit(0.0), vec![m]);
    s.finish(m, 1.0);
    assert_eq!(s.admit(1.0), vec![x]);
}

#[test]
fn mine_shows_own_place_and_rough_wait() {
    let mut s = sched();
    for i in 0..3 {
        s.enqueue(MAIN, 10 + i, I, 0.0);
    }
    s.admit(0.0);
    s.enqueue(MAIN, B, I, 1.0);
    s.enqueue(MAIN, A, I, 2.0);
    assert_eq!(s.mine(C, 2.0), Mine { position: 0, running: 0, wait_s: 0 });
    let a = s.mine(A, 2.0);
    assert_eq!((a.position, a.running), (2, 0));
    // 3 running answers of ~30 s each (default), B takes the first free slot, A the second
    assert!((25..=35).contains(&a.wait_s), "{a:?}");
    assert_eq!(s.mine(10, 2.0), Mine { position: 0, running: 1, wait_s: 0 });
}

#[test]
fn mine_counts_a_model_switch() {
    let mut s = sched();
    let m = s.enqueue(MAIN, B, I, 0.0);
    s.admit(0.0);
    s.enqueue(UNC, A, I, 1.0);
    let a = s.mine(A, 1.0);
    assert_eq!(a.position, 1);
    // main's answer (~30 s) plus the switch (20 s)
    assert!((45..=55).contains(&a.wait_s), "{a:?}");
    s.finish(m, 40.0);
}

#[test]
fn average_answer_time_learns() {
    let mut s = sched();
    for _ in 0..10 {
        let id = s.enqueue(MAIN, A, I, 0.0);
        s.admit(0.0);
        s.finish(id, 100.0);
    }
    let r: Vec<_> = (0..3).map(|i| s.enqueue(MAIN, 10 + i, I, 100.0)).collect();
    s.admit(100.0);
    s.enqueue(MAIN, A, I, 100.0);
    let a = s.mine(A, 100.0);
    assert!(a.wait_s > 80, "{a:?}");
    drop(r);
}
