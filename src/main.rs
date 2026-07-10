use std::collections::BTreeMap;
use zellij_tile::prelude::*;

#[cfg(feature = "tracing")]
pub fn init_tracing() {
    use std::fs::File;
    use std::sync::Arc;
    use tracing_subscriber::layer::SubscriberExt;

    let file = File::create("/host/zj-handful.log");
    let file = match file {
        Ok(file) => file,
        Err(error) => panic!("error creating log file: {:?}", error)
    };

    let writer = tracing_subscriber::fmt::layer()
        .with_writer(Arc::new(file));

    let subscriber = tracing_subscriber::registry()
        .with(writer);

    tracing::subscriber::set_global_default(subscriber)
        .expect("failed to init tracing");
}

#[derive(Debug, Default)]
struct Plugin {
    permission_granted: Option<bool>,
    buffered_events: Vec<Event>,
    buffered_command: Option<Command>,
    clients: Option<Vec<ClientInfo>>,
    tabs: Option<Vec<TabInfo>>,
    picked: Vec<(PaneId, PaneInfo)>,
    render_ui: bool,
}

register_plugin!(Plugin);

#[derive(Debug)]
enum Command {
    Pick(bool),
    Place,
    Throw,
    Toss,
    Spike,
    Squeeze,
    Drop,
    Chuck,
}

impl TryFrom<String> for Command {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "pick" => Ok(Command::Pick(false)),
            "pick-hide" => Ok(Command::Pick(true)),
            "place" => Ok(Command::Place),
            "throw" => Ok(Command::Throw),
            "toss" => Ok(Command::Toss),
            "spike" => Ok(Command::Spike),
            "squeeze" => Ok(Command::Squeeze),
            "drop" => Ok(Command::Drop),
            "chuck" => Ok(Command::Chuck),
            _ => Err(format!("unknown command '{}'", value))
        }
    }
}

impl ZellijPlugin for Plugin {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        #[cfg(feature = "tracing")]
        init_tracing();
        tracing::debug!("tracing initialized");

        let events = &[
            EventType::PermissionRequestResult,
            EventType::ListClients,
            EventType::TabUpdate,
        ];

        subscribe(events);
        tracing::info!("subscribed to {:?}", events);

        let permissions = &[
            PermissionType::ReadApplicationState,
            PermissionType::ChangeApplicationState,
        ];

        request_permission(permissions);
        tracing::info!("requested permissions {:?}", permissions);

        self.render_ui = configuration.get("ui")
            .map(|ui_conf| match ui_conf.as_str() {
                "true" => true,
                _ => false,
            })
            .unwrap_or_default();
    }

    #[tracing::instrument(skip_all)]
    fn update(&mut self, event: Event) -> bool {
        match (&self.permission_granted, &event) {
            (None, Event::PermissionRequestResult(PermissionStatus::Granted)) => {
                tracing::info!("permission granted");
                self.permission_granted = Some(true);
                self.finish_setup();
            },
            (_, Event::PermissionRequestResult(PermissionStatus::Denied)) => {
                self.permission_granted = Some(false);
            },
            (None, _) => {
                self.buffered_events.push(event);
            },
            (Some(true), _) => {
                self.handle_event(event);
            },
            (Some(false), _) => { }
        }

        false
    }

    #[tracing::instrument(skip_all)]
    fn pipe(&mut self, pipe_message: PipeMessage) -> bool {
        // ignore messages with no payload
        let payload = match pipe_message.payload {
            Some(payload) => payload,
            None => return false
        };

        // parse command from payload
        let command = match Command::try_from(payload) {
            Ok(command) => command,
            Err(parse_err) => {
                tracing::error!("{}", parse_err);
                return false;
            }
        };

        self.buffered_command = Some(command);
        self.handle_command();

        false
    }

    fn render(&mut self, _rows: usize, _cols: usize) {
        if !self.render_ui {
            return;
        }
    }
}

impl Plugin {
    #[tracing::instrument(skip_all)]
    fn handle_event(&mut self, event: Event) {
        match event {
            Event::ListClients(clients) => {
                tracing::trace!("got clients");
                self.clients = Some(clients);
                self.handle_command();
            },
            Event::TabUpdate(tabs) => {
                tracing::trace!("got tabs");
                self.tabs = Some(tabs);
                self.clients = None;
                list_clients();
            },
            _ => { }
        }
    }

    #[tracing::instrument(skip_all)]
    fn handle_command(&mut self) -> bool {
        match (&self.tabs, &self.clients) {
            (Some(_), Some(_)) => { },
            _ => {
                tracing::debug!("cannot handle command yet");
                return false;
            }
        };

        if let Some(command) = &self.buffered_command.take() {
            match command {
                Command::Throw => {
                    tracing::trace!("handling throw");

                    // create a new tab and wait to place on it
                    new_tab::<&str>(None, None);
                    self.tabs = None;
                    self.buffered_command = Some(Command::Place);
                },
                Command::Pick(hide) => {
                    return self.pick(*hide);
                },
                Command::Place => self.place(),
                Command::Toss => self.toss(),
                Command::Spike => self.spike(),
                Command::Squeeze => self.squeeze(),
                Command::Drop => self.drop(),
                Command::Chuck => self.chuck(),
            };
        }

        return false;
    }

    #[tracing::instrument(skip_all)]
    fn pick(&mut self, hide: bool) -> bool {
        tracing::trace!("pick called");
        if let Some((id, info)) = self.get_focused_pane_info() {
            if !self.picked.iter().any(|(picked_id, _)| *picked_id == id) {
                tracing::info!("picking pane {:?}", id);
                self.picked.push((id, info));

                if hide {
                    tracing::debug!("hiding pane {:?}", id);
                    hide_pane_with_id(id);
                }
                else {
                    tracing::debug!("highlighting pane {:?}", id);
                    highlight_and_unhighlight_panes(vec![id], Vec::new());
                }

                return true;
            }
        }

        return false;
    }

    #[tracing::instrument(skip_all)]
    fn place(&mut self) {
        tracing::trace!("place called");

        let tabs = self.tabs.as_ref().unwrap();
        let focused_tab = get_focused_tab(tabs);

        if let Some(tab) = focused_tab {
            self.reset_picked_panes();

            tracing::info!("placing {:?}", self.picked);
            let picked_ids = self.picked.iter()
                .map(|(id, _)| id.clone())
                .collect::<Vec<PaneId>>();

            break_panes_to_tab_with_index(picked_ids.as_slice(), tab.position, true);
            self.picked.clear();
        }

        close_self();
    }

    #[tracing::instrument(skip_all)]
    fn toss(&mut self) {
        tracing::trace!("toss called");

        self.reset_picked_panes();

        let picked = self.picked_pane_ids();
        self.picked.clear();

        float_multiple_panes(picked);
        close_self();
    }

    #[tracing::instrument(skip_all)]
    fn spike(&mut self) {
        tracing::trace!("spike called");

        self.reset_picked_panes();

        let picked = self.picked_pane_ids();
        self.picked.clear();
        embed_multiple_panes(picked);
        close_self();
    }

    #[tracing::instrument(skip_all)]
    fn squeeze(&mut self) {
        tracing::trace!("squeeze called");

        self.reset_picked_panes();

        let picked = self.picked_pane_ids();
        self.picked.clear();
        stack_panes(picked);
        close_self();
    }

    #[tracing::instrument(skip_all)]
    fn drop(&mut self) {
        tracing::trace!("chuck called");

        self.reset_picked_panes();
        self.picked.clear();
        close_self();
    }

    #[tracing::instrument(skip_all)]
    fn chuck(&mut self) {
        tracing::trace!("chuck called");

        let picked = self.picked_pane_ids();
        self.picked.clear();
        close_multiple_panes(picked);
        close_self();
    }

    #[tracing::instrument(skip_all)]
    fn finish_setup(&mut self) {
        tracing::debug!("hiding plugin pane and making it unselectable");
        hide_self();
        set_selectable(false);

        while self.buffered_events.len() > 0 {
            let event = self.buffered_events.pop().unwrap();
            self.handle_event(event);
        }
    }

    fn get_focused_pane_info(&self) -> Option<(PaneId, PaneInfo)> {
        for client in self.clients.as_ref()? {
            if client.is_current_client {
                return get_pane_info(client.pane_id)
                    .and_then(|info| Some((client.pane_id, info)));
            }
        }

        None
    }

    fn picked_pane_ids(&self) -> Vec<PaneId> {
        self.picked.iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<PaneId>>()
    }

    fn reset_picked_panes(&self) {
        let picked = self.picked_pane_ids();
        for id in picked.iter() {
            tracing::debug!("showing pane {:?}", id);
            show_pane_with_id(*id, false, false);
        }

        highlight_and_unhighlight_panes(Vec::new(), picked);
    }
}
