//! What a view and the program's handlers say to each other (specification §9): the view's
//! calls, subscriptions and cancels, taken to the handlers, and their answers, progress and pushes,
//! taken back. The same for a view on a terminal (`serve`) and for one in the same process
//! ([`crate::Conversation`]); what carries the messages, and when the handlers' words are taken
//! (the pace of the reader), is the owner's.
//!
//! A request of the view runs on a thread of its own (or of its lane's), and what its handler says
//! comes back through the owner's channel as `Work`, which the owner hands to [`Exchange::on_work`]
//! in the order it came. A deferred handler is given its request here, on the thread that reads the
//! view, in the order the view sent it, and its answer comes back the same way when the program
//! gives it (at once, where it answers before it returns). Nothing here knows of a terminal.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::Arc;

use pencere_wire::kept::{self, Kept};
use pencere_wire::messages::Message;
use serde_json::{Value, json};

use crate::Options;
use crate::handlers::{
    self, Answer, Ask, Call, CallFn, CallHandler, Feed, Flag, Lane, Outbox, Subscription,
    TopicHandler, ViewError, Work, fits, payload_of, read_message, run_call, run_deferred,
    run_topic,
};
use crate::log;
use crate::opening;
use crate::status::{self, Speaker, Spoken};
use crate::{TAKE_TOPIC, Take};

/// How many messages a handler can have waiting for the owner before it has to wait.
pub(crate) const WORK_ROOM: usize = 256;

/// How many bytes of messages toward the view may wait before the owner takes no more from the
/// handlers: what keeps a handler that pushes faster than the view is read from filling the memory.
pub(crate) const WRITE_ROOM: usize = 1 << 20;

/// How many `take`s wait for the view's first subscription to `pencere.take` (§10.9): what a person
/// gives a program in the moments before its page has loaded.
const MOST_WAITING_TAKES: usize = 8;

/// How many calls of the view run at once. A view that asks for more is told `busy`.
const MAX_CALLS: usize = 64;

/// How many calls of the view one lane holds, the one that runs among them. A view that asks for
/// more is told `busy`.
const MAX_IN_A_LANE: usize = 256;

/// Where the messages of the six go toward the view: a terminal's stream, or a conversation's queue.
pub(crate) trait Toward {
    /// Sends `payload`, the text of a message of the six within the limit, toward the view;
    /// whether it went (the view may be gone).
    fn tell(&mut self, payload: &str) -> bool;
}

/// A call of the view that has not been answered.
struct Outstanding {
    /// Raised when the view cancels it or is over.
    flag: Arc<Flag>,
    /// The lane it runs in, if its method has one.
    lane: Option<Arc<str>>,
}

/// The requests of the view that are out, and the lanes the calls run in.
pub(crate) struct Exchange {
    outbox: Outbox,
    /// The number of the view whose requests are served: what an earlier view asked is over.
    view: u64,
    calls: HashMap<u64, Outstanding>,
    subscriptions: HashMap<u64, Arc<Feed>>,
    /// What the terminal handed the program (§10.9) that no subscription to `pencere.take` has
    /// taken yet, oldest first.
    waiting_takes: VecDeque<Value>,
    /// The lanes that have had calls, by name: they last as long as the exchange.
    lanes: HashMap<Arc<str>, Lane>,
    /// What the page left for when it starts again (§9.2): it lasts as long as the exchange.
    kept: Kept,
    /// What the program and its page say of themselves (§7.3).
    spoken: Spoken,
}

impl Exchange {
    /// An exchange whose handlers hand what they say to `outbox`.
    pub(crate) fn new(outbox: Outbox, spoken: Spoken) -> Self {
        Self {
            outbox,
            view: 1,
            calls: HashMap::new(),
            subscriptions: HashMap::new(),
            waiting_takes: VecDeque::new(),
            lanes: HashMap::new(),
            kept: Kept::default(),
            spoken,
        }
    }

    /// What the view sent: one of its three messages, if it is one; whether it was. The view is
    /// not trusted: what is not a `call`, a `subscribe` or a `cancel` within the limits is left.
    pub(crate) fn on_message(
        &mut self,
        options: &Options,
        payload: &str,
        toward: &mut dyn Toward,
    ) -> bool {
        let Some(request) = read_message(payload) else {
            return false;
        };
        match request {
            Message::Call(call) => self.on_call(options, call.id, call.method, call.params, toward),
            Message::Subscribe(subscribe) => self.on_subscribe(
                options,
                subscribe.id,
                subscribe.topic,
                subscribe.params,
                toward,
            ),
            Message::Cancel(cancel) => self.on_cancel(cancel.id),
            Message::Response(_) | Message::Push(_) | Message::Progress(_) => return false,
        }
        true
    }

    /// What the view had asked is over with it: calls are cancelled, subscriptions stop, and what
    /// their handlers still have to say is about a view that is gone. What the view shown next
    /// asks is served as the first view's was; the lanes go on, and so does what the page left (the
    /// next view has to ask for it again).
    pub(crate) fn end_view(&mut self) {
        self.view += 1;
        self.kept.end_view();
        self.spoken.page_gone();
        for (_, call) in self.calls.drain() {
            call.flag.raise();
        }
        for (_, feed) in self.subscriptions.drain() {
            feed.end();
        }
        self.waiting_takes.clear();
    }

    /// The terminal handed the program `take`, a kind of thing the program said it takes (§10.9):
    /// it is pushed at once to each subscription of the view to `pencere.take`, and kept, within
    /// [`MOST_WAITING_TAKES`], for the first one when there is none.
    pub(crate) fn on_take(&mut self, take: &Take, toward: &mut dyn Toward) {
        let value = take.value();
        let mut heard = false;
        for (id, feed) in &self.subscriptions {
            if feed.topic() == TAKE_TOPIC
                && Self::tell(toward, &payload_of(&Message::push(*id, value.clone())))
            {
                heard = true;
            }
        }
        if !heard {
            if self.waiting_takes.len() == MOST_WAITING_TAKES {
                self.waiting_takes.pop_front();
            }
            self.waiting_takes.push_back(value);
        }
    }

    /// The view subscribed to `pencere.take` (§10.9): what waited for it is pushed now.
    fn on_take_subscribed(&mut self, id: u64, toward: &mut dyn Toward) {
        while let Some(value) = self.waiting_takes.pop_front() {
            Self::tell(toward, &payload_of(&Message::push(id, value)));
        }
    }

    fn tell(toward: &mut dyn Toward, payload: &str) -> bool {
        fits(payload) && toward.tell(payload)
    }

    fn tell_failure(toward: &mut dyn Toward, id: u64, error: &ViewError) {
        let message = Message::failure(id, error.code(), error.message().unwrap_or(""));
        Self::tell(toward, &payload_of(&message));
    }

    /// A call of a name the protocol reserves (§9.2): `pencere.log` says a line to the program's log,
    /// and is answered `{}` whether the program has a place for it or not (a view that was told
    /// `not-found` stops saying them); `pencere.kept` and `pencere.keep` are what the page left
    /// for when it starts again; `pencere.title` and `pencere.status` are what the page says to the
    /// program's terminal; `pencere.open` is a file or a folder to open in this machine's own application
    /// for it; any other is a name the library has nothing at.
    fn on_reserved_call(
        &mut self,
        options: &Options,
        id: u64,
        method: &str,
        params: &Value,
        toward: &mut dyn Toward,
    ) {
        match method {
            log::METHOD => {
                if let (Some(sink), Some((level, text))) = (&options.log, log::read(params)) {
                    sink(level, &log::visible(text));
                }
                Self::tell(toward, &payload_of(&Message::answer(id, json!({}))));
            }
            status::TITLE_METHOD => {
                if let Some(title) = status::read_title(params) {
                    self.spoken
                        .change(Some(&self.outbox), |words| words.name(title));
                }
                Self::tell(toward, &payload_of(&Message::answer(id, json!({}))));
            }
            status::STATUS_METHOD => {
                if let Some(said) = status::read_status(params) {
                    self.spoken.change(Some(&self.outbox), |words| {
                        words.say(Speaker::Page, said.as_ref());
                    });
                }
                Self::tell(toward, &payload_of(&Message::answer(id, json!({}))));
            }
            opening::METHOD => match opening::open(params) {
                Ok(()) => {
                    Self::tell(toward, &payload_of(&Message::answer(id, json!({}))));
                }
                Err(why) => {
                    Self::tell_failure(toward, id, &ViewError::with_message(why.code, why.message))
                }
            },
            kept::KEPT => {
                let answer = self.kept.ask();
                Self::answer(toward, id, answer);
            }
            kept::KEEP => match self.kept.leave(params) {
                Ok(answer) => Self::answer(toward, id, answer),
                Err(refused) => Self::tell_failure(
                    toward,
                    id,
                    &ViewError::with_message(refused.code, refused.message),
                ),
            },
            _ => Self::tell_failure(
                toward,
                id,
                &ViewError::with_message("not-found", "there is nothing to call by that name"),
            ),
        }
    }

    /// The program shows the view again after the page failed (§9.8): the view that opens is told
    /// so by each of its `pencere.kept`, and the views after it are not.
    pub(crate) fn shown_again_after_failure(&mut self) {
        self.kept.failed();
    }

    fn on_call(
        &mut self,
        options: &Options,
        id: u64,
        method: String,
        params: Value,
        toward: &mut dyn Toward,
    ) {
        // An id that is out is not used again; a view that does is not following §9.2.
        if self.calls.contains_key(&id) || self.subscriptions.contains_key(&id) {
            return;
        }
        // The names that begin with `pencere.` are the protocol's (§9.2): the library answers the
        // ones it knows, and no handler of the program's is asked for any of them.
        if method.starts_with(log::RESERVED_PREFIX) {
            self.on_reserved_call(options, id, &method, &params, toward);
            return;
        }
        let Some(entry) = options.calls.get(&method) else {
            Self::tell_failure(
                toward,
                id,
                &ViewError::with_message("not-found", "there is nothing to call by that name"),
            );
            return;
        };
        let lane = entry.lane.clone();
        let out = self.calls.values().filter(|call| call.lane == lane).count();
        let (room, why) = match lane {
            None => (MAX_CALLS, "too many calls are being answered"),
            Some(_) => (MAX_IN_A_LANE, "too many calls wait in their lane"),
        };
        if out >= room {
            Self::tell_failure(toward, id, &ViewError::with_message("busy", why));
            return;
        }
        let flag = Arc::new(Flag::new());
        self.calls.insert(
            id,
            Outstanding {
                flag: Arc::clone(&flag),
                lane: lane.clone(),
            },
        );
        let ask = Ask {
            view: self.view,
            id,
        };
        let call = Call::new(ask, method, flag, self.outbox.clone());
        let handler = match &entry.handler {
            CallHandler::Thread(handler) => Arc::clone(handler),
            CallHandler::Deferred(handler) => {
                let handler = Arc::clone(handler);
                let answer = Answer::of_call(ask, self.outbox.clone());
                let ran = run_deferred(ask, move || handler(params, call, answer));
                self.after_deferred(ask, ran, toward);
                return;
            }
        };
        let started = match lane {
            None => handlers::spawn_handler(move || run_call(&*handler, params, &call)),
            Some(lane) => self.queue(lane, handler, params, call),
        };
        if started.is_err() {
            self.calls.remove(&id);
            Self::tell_failure(
                toward,
                id,
                &ViewError::with_message("internal", "the call could not be started"),
            );
        }
    }

    /// Queues a call in its lane, which is started with its first call.
    fn queue(
        &mut self,
        lane: Arc<str>,
        handler: Arc<CallFn>,
        params: Value,
        call: Call,
    ) -> io::Result<()> {
        let started = match self.lanes.entry(lane) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Lane::start()?),
        };
        if started.queue(handler, params, call) {
            Ok(())
        } else {
            Err(io::Error::other("the lane is gone"))
        }
    }

    fn on_subscribe(
        &mut self,
        options: &Options,
        id: u64,
        topic: String,
        params: Value,
        toward: &mut dyn Toward,
    ) {
        if self.calls.contains_key(&id) || self.subscriptions.contains_key(&id) {
            return;
        }
        // A program may give no topic of the reserved names (§9.2); the protocol defines one,
        // `pencere.take` (§10.9), which the library serves for a program that takes anything.
        if topic == TAKE_TOPIC && !options.takes.is_empty() {
            let ask = Ask {
                view: self.view,
                id,
            };
            self.subscriptions
                .insert(id, Arc::new(Feed::new(ask, topic, self.outbox.clone())));
            self.on_take_subscribed(id, toward);
            return;
        }
        let entry = if topic.starts_with(log::RESERVED_PREFIX) {
            None
        } else {
            options.topics.get(&topic)
        };
        let Some(entry) = entry else {
            Self::tell_failure(
                toward,
                id,
                &ViewError::with_message(
                    "not-found",
                    "there is nothing to subscribe to by that name",
                ),
            );
            return;
        };
        let ask = Ask {
            view: self.view,
            id,
        };
        let feed = Arc::new(Feed::new(ask, topic, self.outbox.clone()));
        self.subscriptions.insert(id, Arc::clone(&feed));
        let subscription = Subscription::new(feed);
        let handler = match entry {
            TopicHandler::Thread(handler) => Arc::clone(handler),
            TopicHandler::Deferred(handler) => {
                let handler = Arc::clone(handler);
                let answer = Answer::of_start(ask, self.outbox.clone());
                let ran = run_deferred(ask, move || handler(params, subscription, answer));
                self.after_deferred(ask, ran, toward);
                return;
            }
        };
        let started = handlers::spawn_handler(move || run_topic(&*handler, params, &subscription));
        if started.is_err()
            && let Some(feed) = self.subscriptions.remove(&id)
        {
            feed.end();
            Self::tell_failure(
                toward,
                id,
                &ViewError::with_message("internal", "the subscription could not be started"),
            );
        }
    }

    /// What came of a deferred handler that ran on this thread for `ask`: the answer it gave before
    /// it returned is taken now (the loop that would take it from the channel is this thread), and
    /// a handler that panicked fails its request with the panic's words.
    fn after_deferred(
        &mut self,
        ask: Ask,
        ran: Result<Option<Work>, String>,
        toward: &mut dyn Toward,
    ) {
        match ran {
            Ok(Some(work)) => self.on_work(work, toward),
            Ok(None) => {}
            Err(panic) => {
                let error = ViewError::with_message("internal", panic);
                let work = if self.subscriptions.contains_key(&ask.id) {
                    Work::Started {
                        ask,
                        result: Err(error),
                    }
                } else {
                    Work::Answer {
                        ask,
                        result: Err(error),
                    }
                };
                self.on_work(work, toward);
            }
        }
    }

    /// The view gives up a call that is out, or ends a subscription; an id that is not out
    /// changes nothing (§9.2).
    fn on_cancel(&mut self, id: u64) {
        if let Some(call) = self.calls.remove(&id) {
            call.flag.raise();
        } else if let Some(feed) = self.subscriptions.remove(&id) {
            feed.end();
        }
    }

    /// What a handler handed over: an answer, how far a call has got, a push, or how the start of
    /// a subscription went. The program's requests of its view (`Work::Control`) and the end of a
    /// command the terminal was lent to are the owner's, and are not handed here.
    pub(crate) fn on_work(&mut self, work: Work, toward: &mut dyn Toward) {
        match work {
            // About a view that is gone: its requests are over with it.
            Work::Answer { ask, .. }
            | Work::Progress { ask, .. }
            | Work::Started { ask, .. }
            | Work::Push { ask, .. }
                if ask.view != self.view => {}
            Work::Answer {
                ask: Ask { id, .. },
                result,
            } => {
                // Cancelled, or the view is over: the answer would be ignored.
                let Some(call) = self.calls.remove(&id) else {
                    return;
                };
                if call.flag.is_raised() {
                    return;
                }
                match result {
                    Ok(value) => Self::answer(toward, id, value),
                    Err(error) => Self::tell_failure(toward, id, &error),
                }
            }
            Work::Progress {
                ask: Ask { id, .. },
                payload,
            } => {
                if self
                    .calls
                    .get(&id)
                    .is_some_and(|call| !call.flag.is_raised())
                {
                    Self::tell(toward, &payload);
                }
            }
            Work::Push {
                ask: Ask { id, .. },
                payload,
            } => {
                if self.subscriptions.contains_key(&id) {
                    Self::tell(toward, &payload);
                }
            }
            Work::Started {
                ask: Ask { id, .. },
                result,
            } => {
                if let Err(error) = result
                    && let Some(feed) = self.subscriptions.remove(&id)
                {
                    feed.end();
                    Self::tell_failure(toward, id, &error);
                }
            }
            Work::Control(_) | Work::Returned(_) | Work::Said => {}
        }
    }

    /// The response that ends a call with `result`: never `null`, nothing to say is `{}`.
    fn answer(toward: &mut dyn Toward, id: u64, result: Value) {
        let result = if result.is_null() {
            Value::Object(serde_json::Map::new())
        } else {
            result
        };
        let payload = payload_of(&Message::answer(id, result));
        if !fits(&payload) {
            Self::tell_failure(
                toward,
                id,
                &ViewError::with_message(
                    "message-too-long",
                    "the result is over the limit of a message",
                ),
            );
            return;
        }
        Self::tell(toward, &payload);
    }
}

impl Drop for Exchange {
    /// What is out is over: its handlers are told, and the subscriptions' cleanups run.
    fn drop(&mut self) {
        self.end_view();
    }
}
