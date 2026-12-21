use crate::client::WMClient;
use crate::config::expmap::Expmap;
use crate::config::expmap_operator::ExpmapOperator;
use crate::config::Config;
use crate::emit_handler::EmitHandler;
use crate::event::Event;
use crate::operator_double_tap::DoubleTapOperator;
use crate::operator_multi_purpose::MultiPurposeOperator;
use crate::operator_oneshot::OneshotOperator;
use crate::operator_sim::SimOperator;
use crate::operator_throttle::ThrottleOperator;
use crate::operators::{ActiveOperator, OperatorAction, OperatorEntry, StaticOperator};
use crate::timeout_manager::TimeoutManager;
use crate::KeyValue;
use evdev::KeyCode as Key;
use std::collections::HashMap;
use std::rc::Rc;

pub struct OperatorHandler {
    active: Vec<Box<dyn ActiveOperator>>,
    candidates: Option<Candidates>,
    lookup_map: HashMap<Key, Vec<OperatorEntry>>,
    emit_handler: EmitHandler,
}

/// Operators start matching when their start_key is pressed.
/// Operators remain candidates until there is only one candidate left,
/// and that operator then becomes active, and is placed as the right-most operator.
/// Operators are given events from the left first, and can choose to emit to the next
/// operator or to the standard modmap.
/// The logic is:
///   1. Try all active operators in the order they were activated.
///   2. Try all candidates. They have no order, and there's no active operators after
///      the candidates.
///   3. Lookup operators that have the keypress as start_key.
///   4. Let the event go to next level.
///
/// Candidates are needed to handle two operators like: Simultaneous(A,B) and Simultaneous(A,C). It's
/// not possible to determine which mapping to choose, when A is pressed. So the events
/// must be buffered until it's known which operator should handle the event.
///
/// Active operators are needed to handle Simultaneous(A,B) -> 1. The events 'ABaAbB' has an overlap
/// where the first operator handles the first part 'ABaAb' -> (1,A), and the second operator
/// handles the last part 'AB'. If operators were only static, then it would be more complicated
/// because they would have to keep track of the whether 'b' should be squashed or let through.
impl OperatorHandler {
    pub fn new(config: &Config) -> Option<OperatorHandler> {
        if config.experimental_map.is_empty() {
            return None;
        };

        let mut lookup_map: HashMap<Key, Vec<OperatorEntry>> = HashMap::new();

        for expmap in &config.experimental_map {
            let bypass = config.bypass.overwrite(expmap.bypass);

            for chord in &expmap.chords {
                if chord.keys.len() < 2 {
                    panic!("There must be at least two keys for a chord.");
                }

                // Chords need a definition for each start_key.
                for key in &chord.keys {
                    append(*key, SimOperator::get_ops(chord.clone().finish(bypass)), &mut lookup_map, expmap);
                }
            }

            for (key, op) in &expmap.remap {
                for operator in get_static_operators(op, bypass) {
                    append(*key, operator, &mut lookup_map, expmap);
                }
            }
        }

        Some(OperatorHandler {
            active: vec![],
            candidates: None,
            lookup_map,
            emit_handler: EmitHandler::new(),
        })
    }

    #[cfg(test)]
    pub fn assert_base_state(&self) {
        assert!(self.active.is_empty());
        assert!(self.candidates.is_none());
        self.emit_handler.assert_base_state();
    }

    #[cfg(test)]
    pub fn map_evs(&mut self, events: Vec<Event>) -> Vec<Event> {
        let mut wmclient = WMClient::new("none", Box::new(crate::client::null_client::NullClient), false);
        let timeout_manager = Rc::new(TimeoutManager::new());
        self.map_events(events, &mut wmclient, &timeout_manager)
    }

    pub fn map_events(
        &mut self,
        events: Vec<Event>,
        wmclient: &mut WMClient,
        timeout_manager: &Rc<TimeoutManager>,
    ) -> Vec<Event> {
        events
            .into_iter()
            .flat_map(|event| {
                self.emit_handler.on_event(&event);

                let events = process_event(
                    event,
                    &mut self.active,
                    &mut self.candidates,
                    &self.lookup_map,
                    wmclient,
                    timeout_manager,
                );

                self.emit_handler.map_output(events)
            })
            .collect()
    }
}

/// Makes the static operators, that is needed for the given configuration file definition.
fn get_static_operators(op: &ExpmapOperator, bypass: bool) -> Vec<Box<dyn StaticOperator>> {
    match op {
        ExpmapOperator::DoubleTap(dbltap) => vec![DoubleTapOperator::get_ops(dbltap.clone().finish(bypass))],
        ExpmapOperator::Throttle(definition) => vec![ThrottleOperator::get_ops(definition.clone().finish(bypass))],
        ExpmapOperator::OneShot(definition) => vec![OneshotOperator::get_ops(definition.clone().finish(bypass))],
        ExpmapOperator::MultiPurpose(definition) => {
            vec![MultiPurposeOperator::get_ops(definition.clone().finish(bypass))]
        }
        ExpmapOperator::Select(operators) => operators
            .iter()
            .flat_map(|operator| get_static_operators(operator, bypass))
            .collect(),
    }
}

fn append(
    key: Key,
    operator: Box<dyn StaticOperator>,
    lookup_map: &mut HashMap<Key, Vec<OperatorEntry>>,
    expmap: &Expmap,
) {
    let entry = OperatorEntry {
        operator,
        application: expmap.application.clone(),
        title: expmap.window.clone(),
    };
    match lookup_map.get_mut(&key) {
        Some(current) => {
            current.push(entry);
        }
        None => {
            lookup_map.insert(key, vec![entry]);
        }
    };
}

#[derive(Debug)]
enum CandidateState {
    Canceled,
    Done,
    Matching,
}

#[derive(Debug)]
struct Candidate {
    operator: Box<dyn ActiveOperator>,
    state: CandidateState,
    output: Vec<Event>,
}

#[derive(Debug)]
struct Candidates {
    // start_key and events are given to the candidates, and buffered here
    // in case all candidates cancel.
    start_event: Event,
    events: Vec<Event>,
    operators: Vec<Candidate>,
}

// Nodes that exist on the stack, that still needs to be processed.
#[derive(Debug)]
enum Node {
    Event(Event),
    Operator(Box<dyn ActiveOperator>),
    CandidateChosen(usize),
    CandidatesCanceled,
}

// The point that is being processed is in the middle of the left-stack and the right-operators.
// Candidates only exist if there is no right-operators.
// The right-most event is always processed first. This is also true for the events emitted during
// processing.
fn process_event(
    event: Event,
    right: &mut Vec<Box<dyn ActiveOperator>>,
    candidates: &mut Option<Candidates>,
    lookup_map: &HashMap<Key, Vec<OperatorEntry>>,
    wmclient: &mut WMClient,
    timeout_manager: &Rc<TimeoutManager>,
) -> Vec<Event> {
    // The events that have passed fully through the operators.
    let mut emit: Vec<Event> = vec![];
    // The stack, that still needs processing.
    let mut left: Vec<Node> = vec![Node::Event(event)];

    loop {
        match left.pop() {
            Some(Node::Event(event)) => {
                match right.pop() {
                    // Map the event with the operator to the right.
                    Some(mut operator) => match operator.on_event(&event) {
                        OperatorAction::Unhandled => {
                            // Move operator one to the left
                            left.push(Node::Operator(operator));
                            left.push(Node::Event(event));
                        }
                        OperatorAction::Partial(events) => {
                            // Leave operator where it is.
                            left.push(Node::Operator(operator));

                            unhandled_back_to_stack(events, &mut left);
                        }
                        OperatorAction::Done(events) => {
                            // Implicitly drops operator
                            unhandled_back_to_stack(events, &mut left);
                        }
                        OperatorAction::Undecided | OperatorAction::Cancel => {
                            unreachable!()
                        }
                    },

                    // No more operators
                    None => {
                        match candidates {
                            Some(candidates) => {
                                candidates.events.push(event.clone());
                                try_candidates(event, &mut left, candidates)
                            }
                            None => static_lookup(
                                event,
                                &mut left,
                                candidates,
                                lookup_map,
                                &mut emit,
                                wmclient,
                                timeout_manager,
                            ),
                        };
                    }
                };
            }

            Some(Node::Operator(operator)) => {
                right.push(operator);
            }

            Some(Node::CandidateChosen(chosen)) => {
                let candidate = candidates.take().unwrap().operators.into_iter().nth(chosen).unwrap();

                if !matches!(candidate.state, CandidateState::Done) {
                    left.push(Node::Operator(candidate.operator));
                }

                unhandled_back_to_stack(candidate.output, &mut left);
            }

            Some(Node::CandidatesCanceled) => {
                let taken = candidates.take().unwrap();

                // start_key didn't match anything, so emit.
                emit.push(taken.start_event.clone());
                // Start over from the next event.
                unhandled_back_to_stack(taken.events, &mut left);
            }

            None => {
                // No more nodes to process, so all events have gone through the pipeline.
                return emit;
            }
        };
    }
}

fn unhandled_back_to_stack(events: Vec<Event>, nodes: &mut Vec<Node>) {
    nodes.extend(
        events
            .iter()
            .rev()
            .map(|event| Node::Event(event.clone()))
            .collect::<Vec<_>>(),
    );
}

fn try_candidates(event: Event, left: &mut Vec<Node>, candidates: &mut Candidates) {
    let mut first = true;

    for (usize, candidate) in candidates.operators.iter_mut().enumerate() {
        match candidate.state {
            CandidateState::Canceled => {
                continue;
            }
            CandidateState::Done => {
                if first {
                    if !matches!(event, Event::Tick) {
                        todo!()
                    }
                    candidate.output.push(event.clone());

                    left.push(Node::CandidateChosen(usize));
                    return;
                } else {
                    candidate.output.push(event.clone());
                }
            }
            CandidateState::Matching => {
                match candidate.operator.on_event(&event) {
                    OperatorAction::Undecided => {
                        first = false;
                    }
                    OperatorAction::Cancel => {
                        candidate.state = CandidateState::Canceled;
                    }
                    OperatorAction::Unhandled => {
                        candidate.output.push(event.clone());

                        if first {
                            left.push(Node::CandidateChosen(usize));
                            return;
                        }
                    }
                    OperatorAction::Partial(events) => {
                        candidate.output.extend(events);

                        if first {
                            left.push(Node::CandidateChosen(usize));
                            return;
                        }
                    }
                    OperatorAction::Done(events) => {
                        candidate.output.extend(events);
                        candidate.state = CandidateState::Done;

                        if first {
                            left.push(Node::CandidateChosen(usize));
                            return;
                        }
                    }
                };
            }
        };
    }

    if first {
        // all canceled
        left.push(Node::CandidatesCanceled);
    }
}

fn static_lookup(
    event: Event,
    left: &mut Vec<Node>,
    candidates: &mut Option<Candidates>,
    lookup_map: &HashMap<Key, Vec<OperatorEntry>>,
    emit: &mut Vec<Event>,
    wmclient: &mut WMClient,
    timeout_manager: &Rc<TimeoutManager>,
) {
    debug_assert!(candidates.is_none());

    let (device, key_event) = match &event {
        Event::Key(device, key_event) => (device, key_event),
        Event::Tick => {
            // Ignore, because static operators can't be triggered by timeout.
            return;
        }
        _ => {
            emit.push(event);
            return;
        }
    };

    if !matches!(key_event.value, KeyValue::Press) {
        emit.push(Event::Key(device.clone(), key_event.clone()));
        return;
    }

    // Static operators
    match lookup_map.get(&key_event.key) {
        Some(entries) => {
            debug_assert!(!entries.is_empty());

            let new_candidates: Vec<_> = entries
                .iter()
                .filter(|entry| {
                    if let Some(window_matcher) = &entry.title {
                        if !wmclient.match_window(window_matcher) {
                            return false;
                        }
                    }

                    if let Some(application_matcher) = &entry.application {
                        if !wmclient.match_application(application_matcher) {
                            return false;
                        }
                    }

                    true
                })
                .map(|entry| Candidate {
                    operator: entry.operator.get_active(&event, timeout_manager),
                    state: CandidateState::Matching,
                    output: vec![],
                })
                .collect();

            let candidates = candidates.insert(Candidates {
                start_event: event.clone(),
                events: vec![],
                operators: new_candidates,
            });

            try_candidates(event, left, candidates);
        }
        None => {
            emit.push(Event::Key(device.clone(), key_event.clone()));
        }
    };
}
