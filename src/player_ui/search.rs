use super::{App, Message, QueueItem, artwork, context, dock, library::background, material};
use godzee_music::library::{Library, playlists::SavedTrack};
use iced::{
    Alignment, Border, Color, ContentFit, Element, Fill, Subscription, Task,
    keyboard::{self, Key, key::Named},
    widget::{
        Space, column, container, image, operation, row, rule::horizontal, scrollable, text,
        text_input,
    },
};
use std::{sync::Arc, time::Duration};

type Hits = Arc<[(SavedTrack, String)]>;
pub(super) const INPUT: &str = "global-search-input";
const LIST: &str = "global-search-results";
const SEARCH_LIMIT: usize = 24;
const COVER_SIDE: u32 = 96;
const COVER_SLOTS: usize = 4;
const MUTED: Color = material::SECONDARY;

#[derive(Debug, Clone, Default)]
enum Cover {
    #[default]
    Loading,
    Ready(image::Handle),
    Unavailable,
}

#[derive(Debug, Clone)]
pub(super) enum Msg {
    Open,
    Close,
    Query(String),
    Debounced(u64),
    Scope(Scope),
    Move(bool),
    Submit,
    Play {
        revision: u64,
        index: usize,
    },
    Command(Command),
    Results(u64, Result<Hits, String>),
    Cover {
        revision: u64,
        index: usize,
        result: Result<Option<image::Handle>, String>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Command {
    Library,
    Playlists,
    OpenFiles,
    Settings,
}
impl Command {
    fn label(self) -> &'static str {
        match self {
            Self::Library => "Go to library",
            Self::Playlists => "Go to playlists",
            Self::OpenFiles => "Open files",
            Self::Settings => "Open settings",
        }
    }
    fn action(self) -> Message {
        match self {
            Self::Library => Message::ShowLibrary,
            Self::Playlists => Message::ShowPlaylists,
            Self::OpenFiles => Message::Browse,
            Self::Settings => Message::ShowSettings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Scope {
    #[default]
    YouTube,
    Local,
}

#[derive(Default, PartialEq, Eq)]
enum Lookup {
    #[default]
    Idle,
    Searching,
    SubmitOnCompletion,
    Debouncing,
    SubmitOnDebounce,
}

#[derive(Default)]
pub(super) struct Pane {
    pub(super) open: bool,
    query: String,
    scope: Scope,
    hits: Hits,
    covers: Vec<Cover>,
    selected: usize,
    revision: u64,
    lookup_state: Lookup,
    error: Option<String>,
}

pub(super) fn keys(search_active: bool) -> Subscription<Message> {
    let global = iced::event::listen_with(|event, _, _| {
        if let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Character(key),
            modifiers,
            repeat: false,
            ..
        }) = event
            && modifiers == keyboard::Modifiers::CTRL
            && key.eq_ignore_ascii_case("k")
        {
            Some(Message::Search(Msg::Open))
        } else {
            None
        }
    });
    if !search_active {
        return global;
    }
    let navigation = iced::event::listen_with(|event, _, _| {
        let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(key),
            ..
        }) = event
        else {
            return None;
        };
        Some(Message::Search(match key {
            Named::Escape => Msg::Close,
            Named::ArrowDown => Msg::Move(true),
            Named::ArrowUp => Msg::Move(false),
            _ => return None,
        }))
    });
    Subscription::batch([global, navigation])
}

fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds % 3600) / 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn duration_label(track: &SavedTrack) -> String {
    let duration = match track {
        SavedTrack::YouTube(t) => t.duration,
        SavedTrack::Imported(t) => t
            .metadata
            .duration_ms
            .filter(|millis| *millis > 0)
            .map(Duration::from_millis),
        _ => None,
    };
    duration.map(clock).unwrap_or_default()
}

fn load_cover(
    client: &artwork::CoverClient,
    track: &SavedTrack,
) -> Result<Option<image::Handle>, String> {
    match track {
        SavedTrack::YouTube(track) => artwork::youtube_cover(client, track, COVER_SIDE),
        SavedTrack::File(track) => Ok(artwork::cover(&track.path, COVER_SIDE)),
        SavedTrack::StereoCheck | SavedTrack::Imported(_) => Ok(None),
    }
}

fn art(cover: Option<&Cover>) -> Element<'_, Message> {
    let side = 44.;
    match cover {
        Some(Cover::Ready(handle)) => image(handle)
            .width(side)
            .height(side)
            .content_fit(ContentFit::Cover)
            .border_radius(material::INNER_RADIUS)
            .into(),
        Some(Cover::Unavailable) => container(Space::new().width(side).height(side))
            .style(|_| container::Style {
                background: Some(Color::from_rgb8(27, 29, 32).into()),
                border: Border::default().rounded(material::INNER_RADIUS),
                ..Default::default()
            })
            .into(),
        _ => super::skeleton::block(side, side),
    }
}

impl Pane {
    fn lookup(
        &mut self,
        db: Option<&Library>,
        youtube: Arc<godzee_music::providers::youtube::Youtube>,
    ) -> Task<Message> {
        if self.lookup_state != Lookup::Idle || self.query.trim().is_empty() {
            return Task::none();
        }
        self.lookup_state = Lookup::Searching;
        let db = db.cloned();
        let query = self.query.clone();
        let revision = self.revision;
        let scope = self.scope;
        Task::perform(
            async move {
                match scope {
                    Scope::YouTube => youtube
                        .search_music(&query, SEARCH_LIMIT)
                        .await
                        .map(|tracks| {
                            Arc::from(
                                tracks
                                    .into_iter()
                                    .map(|t| {
                                        (SavedTrack::YouTube(t), String::from("YouTube Music"))
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        })
                        .map_err(|e| e.to_string()),
                    Scope::Local => {
                        background(move || {
                            let db = match db {
                                Some(db) => db,
                                None => Library::local()?,
                            };
                            db.search_tracks(&query).map(|tracks| {
                                Arc::from(
                                    tracks
                                        .into_iter()
                                        .take(SEARCH_LIMIT)
                                        .map(|(t, a)| (SavedTrack::File(t), a))
                                        .collect::<Vec<_>>(),
                                )
                            })
                        })
                        .await
                    }
                }
            },
            move |result| Message::Search(Msg::Results(revision, result)),
        )
    }

    fn load_covers(&mut self) -> Task<Message> {
        self.covers = vec![Cover::Loading; self.hits.len()];
        let revision = self.revision;
        let slots = Arc::new(tokio::sync::Semaphore::new(COVER_SLOTS));
        let client = Arc::new(artwork::CoverClient::default());
        let tasks = self
            .hits
            .iter()
            .enumerate()
            .map(|(index, (track, _))| {
                let track = track.clone();
                let client = Arc::clone(&client);
                let slots = Arc::clone(&slots);
                let task = Task::perform(
                    async move {
                        let result = match slots.acquire_owned().await {
                            Ok(_permit) => {
                                tokio::task::spawn_blocking(move || load_cover(&client, &track))
                                    .await
                                    .map_err(|e| e.to_string())
                                    .and_then(|result| result)
                            }
                            Err(e) => Err(e.to_string()),
                        };
                        (index, result)
                    },
                    move |(index, result)| {
                        Message::Search(Msg::Cover {
                            revision,
                            index,
                            result,
                        })
                    },
                );
                task
            })
            .collect::<Vec<_>>();
        Task::batch(tasks)
    }

    fn commands(&self) -> impl Iterator<Item = Command> {
        let term = self.query.trim().to_lowercase();
        [
            Command::Library,
            Command::Playlists,
            Command::OpenFiles,
            Command::Settings,
        ]
        .into_iter()
        .filter(move |cmd| cmd.label().to_lowercase().contains(&term))
    }

    pub(super) fn view(
        &self,
        window: iced::Size,
        appearance: material::Appearance,
    ) -> Element<'_, Message> {
        let input = text_input("What do you want to listen to?", &self.query)
            .id(INPUT)
            .on_input(|s| Message::Search(Msg::Query(s)))
            .on_submit(Message::Search(Msg::Submit))
            .size(17)
            .padding([12, 4])
            .style(material::search_field);
        let header = row![
            dock::icon!("search"),
            input,
            material::button(text("esc").size(11))
                .style(dock::soft_button)
                .on_press(Message::Search(Msg::Close))
        ]
        .align_y(Alignment::Center)
        .spacing(12);
        let sources = row![
            material::button("YouTube Music")
                .style(if self.scope == Scope::YouTube {
                    dock::soft_button
                } else {
                    material::text_button
                })
                .on_press(Message::Search(Msg::Scope(Scope::YouTube))),
            material::button("Local library")
                .style(if self.scope == Scope::Local {
                    dock::soft_button
                } else {
                    material::text_button
                })
                .on_press(Message::Search(Msg::Scope(Scope::Local)))
        ]
        .spacing(3);
        let sources = container(sources).padding(3).style(|_| container::Style {
            background: Some(material::glaze(0.055, 0.02)),
            border: Border {
                radius: 22.into(),
                width: 1.,
                color: Color::from_rgba(1., 1., 1., 0.10),
            },
            ..Default::default()
        });
        let sources = row![sources, iced::widget::space::horizontal()].align_y(Alignment::Center);
        let mut page = column![header, sources, horizontal(1)].spacing(12);
        let mut rows = column![].spacing(2);
        let commands: Vec<_> = self.commands().collect();
        if let Some(error) = &self.error {
            rows = rows.push(text(error).size(13));
        } else if self.query.trim().is_empty() && self.hits.is_empty() {
            rows = rows.push(
                text("Search songs on YouTube Music or in your own library.")
                    .size(13)
                    .color(MUTED),
            );
        } else if self.hits.is_empty() && self.lookup_state != Lookup::Idle {
            rows = rows.push(super::skeleton::rows(7, true));
        } else if self.hits.is_empty() && commands.is_empty() {
            rows = rows.push(
                text(format!(
                    "No songs match \u{201c}{}\u{201d}.",
                    self.query.trim()
                ))
                .size(13)
                .color(MUTED),
            );
        }
        if !self.hits.is_empty() {
            rows = rows.push(text("Songs").size(12).color(MUTED));
            for (i, (track, album)) in self.hits.iter().enumerate() {
                let artist = match track {
                    SavedTrack::File(t) => t.artist.as_str(),
                    SavedTrack::YouTube(t) => t.artist.as_str(),
                    SavedTrack::StereoCheck => "",
                    SavedTrack::Imported(t) => {
                        t.metadata.artists.first().map_or("", String::as_str)
                    }
                };
                let label = match (artist, album.as_str()) {
                    ("", album) => text(album),
                    (artist, "") => text(artist),
                    _ => text(format!("{artist} \u{b7} {album}")),
                };
                let duration = duration_label(track);
                let mut content = row![
                    art(self.covers.get(i)),
                    container(
                        column![
                            text(track.title())
                                .size(15)
                                .color(material::TEXT)
                                .wrapping(text::Wrapping::None),
                            label.size(12).color(MUTED).wrapping(text::Wrapping::None),
                        ]
                        .spacing(2)
                    )
                    .width(Fill)
                    .clip(true),
                ]
                .spacing(12)
                .align_y(Alignment::Center);
                if !duration.is_empty() {
                    content =
                        content.push(text(duration).size(12).font(material::CLOCK).color(MUTED));
                }
                let item = material::button(content)
                    .width(Fill)
                    .padding([6, 10])
                    .style(if self.selected == i {
                        dock::soft_button
                    } else {
                        material::text_button
                    })
                    .on_press(Message::Search(Msg::Play {
                        revision: self.revision,
                        index: i,
                    }));
                let mut item = row![item, dock::save_button(move || track.clone())]
                    .spacing(4)
                    .align_y(Alignment::Center);
                if let SavedTrack::YouTube(youtube) = track {
                    item = item.push(dock::download_button(youtube.clone(), Message::Download));
                }
                rows = rows.push(context::row(item, move |point| {
                    Message::TrackMenu(track.clone(), point)
                }));
            }
        }
        if !commands.is_empty() {
            rows = rows.push(text("Commands").size(12).color(MUTED));
            for (i, command) in commands.into_iter().enumerate() {
                let icon = match command {
                    Command::Library => dock::icon!("library"),
                    Command::Playlists => dock::icon!("playlist-add"),
                    Command::OpenFiles => dock::icon!("folder"),
                    Command::Settings => dock::icon!("settings"),
                };
                rows = rows.push(
                    material::button(
                        row![
                            icon,
                            text(command.label())
                                .size(14)
                                .color(Color::from_rgb8(233, 233, 236))
                        ]
                        .align_y(Alignment::Center)
                        .spacing(9),
                    )
                    .padding([8, 10])
                    .width(Fill)
                    .style(if self.selected == self.hits.len() + i {
                        dock::soft_button
                    } else {
                        material::text_button
                    })
                    .on_press(Message::Search(Msg::Command(command))),
                );
            }
        }
        let list_height = (window.height - 190.).clamp(140., f32::MAX);
        page = page.push(
            container(material::scrollable(rows).id(LIST))
                .height(list_height)
                .clip(true),
        );
        container(material::floating(appearance, page, 20, Fill, Fill))
            .width(Fill)
            .height(Fill)
            .into()
    }
}

impl App {
    pub(super) fn search_action(&mut self, msg: Msg) -> Task<Message> {
        let active = self.search.open;
        match msg {
            Msg::Open => {
                if !active {
                    self.search.query.clear();
                    self.search.hits = Arc::default();
                    self.search.covers.clear();
                    self.search.selected = 0;
                    if self.search.lookup_state == Lookup::SubmitOnCompletion {
                        self.search.lookup_state = Lookup::Searching;
                    }
                    self.search.error = None;
                    self.search.revision += 1;
                }
                self.menu = None;
                self.search.open = !active;
                if active {
                    return Task::none();
                }
                return operation::focus(INPUT);
            }
            Msg::Results(revision, result) => {
                let submit =
                    std::mem::take(&mut self.search.lookup_state) == Lookup::SubmitOnCompletion;
                if !active {
                    return Task::none();
                }
                if revision != self.search.revision {
                    let task = self
                        .search
                        .lookup(self.library.database(), self.youtube.clone());
                    if submit && self.search.lookup_state == Lookup::Searching {
                        self.search.lookup_state = Lookup::SubmitOnCompletion;
                    }
                    return task;
                }
                match result {
                    Ok(hits) => {
                        self.search.hits = hits;
                        let covers = self.search.load_covers();
                        if submit {
                            return Task::batch([covers, self.search_action(Msg::Submit)]);
                        }
                        return covers;
                    }
                    Err(e) => self.search.error = Some(e),
                }
                if submit {
                    return self.search_action(Msg::Submit);
                }
            }
            Msg::Cover {
                revision,
                index,
                result,
            } => {
                if active
                    && revision == self.search.revision
                    && let Some(slot) = self.search.covers.get_mut(index)
                {
                    *slot = match result {
                        Ok(Some(cover)) => Cover::Ready(cover),
                        _ => Cover::Unavailable,
                    };
                }
            }
            _ if !active => {}
            Msg::Close => self.search.open = false,
            Msg::Scope(scope) => {
                self.search.scope = scope;
                return self.search_action(Msg::Query(self.search.query.clone()));
            }
            Msg::Debounced(revision) => {
                if revision == self.search.revision
                    && matches!(
                        self.search.lookup_state,
                        Lookup::Debouncing | Lookup::SubmitOnDebounce
                    )
                {
                    let submit = self.search.lookup_state == Lookup::SubmitOnDebounce;
                    self.search.lookup_state = Lookup::Idle;
                    let task = self
                        .search
                        .lookup(self.library.database(), self.youtube.clone());
                    if submit && self.search.lookup_state == Lookup::Searching {
                        self.search.lookup_state = Lookup::SubmitOnCompletion;
                    }
                    return task;
                }
            }
            Msg::Query(query) => {
                self.search.query = query;
                self.search.revision += 1;
                self.search.selected = 0;
                self.search.error = None;
                self.search.hits = Arc::default();
                self.search.covers.clear();
                self.search.lookup_state = match self.search.lookup_state {
                    Lookup::Searching | Lookup::SubmitOnCompletion => Lookup::Searching,
                    _ => Lookup::Debouncing,
                };
                let revision = self.search.revision;
                return Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        revision
                    },
                    |revision| Message::Search(Msg::Debounced(revision)),
                );
            }
            Msg::Move(down) => {
                let Some(last) =
                    (self.search.hits.len() + self.search.commands().count()).checked_sub(1)
                else {
                    return Task::none();
                };
                self.search.selected = if down {
                    (self.search.selected + 1).min(last)
                } else {
                    self.search.selected.saturating_sub(1)
                };
                return operation::snap_to(
                    LIST,
                    scrollable::RelativeOffset {
                        x: 0.,
                        y: self.search.selected as f32 / last.max(1) as f32,
                    },
                );
            }
            Msg::Command(command) => {
                self.search.open = false;
                return self.handle(command.action());
            }
            Msg::Submit => {
                if self.search.selected < self.search.hits.len() {
                    return self.search_action(Msg::Play {
                        revision: self.search.revision,
                        index: self.search.selected,
                    });
                }
                let command = self
                    .search
                    .commands()
                    .nth(self.search.selected.saturating_sub(self.search.hits.len()));
                if (self.search.lookup_state == Lookup::Idle || self.search.query.trim().is_empty())
                    && let Some(command) = command
                {
                    return self.search_action(Msg::Command(command));
                }
                if !self.search.query.trim().is_empty() {
                    self.search.lookup_state = match self.search.lookup_state {
                        Lookup::Searching => Lookup::SubmitOnCompletion,
                        Lookup::Debouncing => Lookup::SubmitOnDebounce,
                        Lookup::SubmitOnCompletion => Lookup::SubmitOnCompletion,
                        Lookup::SubmitOnDebounce => Lookup::SubmitOnDebounce,
                        Lookup::Idle => Lookup::Idle,
                    };
                }
            }
            Msg::Play { revision, index } => {
                if revision == self.search.revision && index < self.search.hits.len() {
                    self.search.open = false;
                    let items = self
                        .search
                        .hits
                        .iter()
                        .map(|(track, _)| QueueItem::from_saved(track))
                        .collect::<Vec<_>>();
                    self.play_from(items, index);
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str) -> SavedTrack {
        SavedTrack::YouTube(godzee_music::providers::youtube::Track {
            id: id.to_owned().try_into().unwrap(),
            title: title.into(),
            artist: "Artist".into(),
            thumbnail: None,
            duration: Some(Duration::from_secs(185)),
        })
    }

    #[test]
    fn durations_are_shown_as_clock_labels() {
        assert_eq!(clock(Duration::from_secs(185)), "3:05");
        assert_eq!(clock(Duration::from_secs(3605)), "1:00:05");
        assert_eq!(duration_label(&track("song0000001", "One")), "3:05");
        assert_eq!(
            duration_label(&SavedTrack::StereoCheck),
            "",
            "unknown durations stay hidden"
        );
    }

    #[test]
    fn playing_a_search_result_queues_every_result_from_that_point() -> anyhow::Result<()> {
        let mut app = App::new(
            iced::Theme::Dark,
            godzee_music::audio::Player::new()?,
            std::iter::empty(),
            vec![godzee_music::audio::OutputDevice::System],
        );
        app.search.open = true;
        app.search.revision = 4;
        app.search.hits = Arc::from([
            (track("song0000001", "First"), "YouTube Music".to_string()),
            (track("song0000002", "Second"), "YouTube Music".to_string()),
            (track("song0000003", "Third"), "YouTube Music".to_string()),
        ]);
        let _ = app.update(Message::Search(Msg::Play {
            revision: 4,
            index: 1,
        }));
        assert!(!app.search.open);
        assert_eq!(app.queue.entries().len(), 3);
        assert_eq!(app.queue.index(), 1);
        assert_eq!(app.queue.current().unwrap().title(), "Second");
        assert_eq!(app.queue.entries()[2].title(), "Third");
        let stale = app.queue.index();
        let _ = app.update(Message::Search(Msg::Play {
            revision: 3,
            index: 0,
        }));
        assert_eq!(
            app.queue.index(),
            stale,
            "stale results cannot start playback"
        );
        Ok(())
    }

    #[test]
    fn track_menu_offers_download_only_for_youtube_songs() {
        let youtube = App::track_actions(&track("song0000001", "Online"));
        assert!(youtube.iter().any(|(label, _)| *label == "Download"));
        let local = App::track_actions(&SavedTrack::File(godzee_music::library::Track {
            title: "Local".into(),
            artist: "Artist".into(),
            path: std::path::PathBuf::from("local.wav"),
        }));
        assert!(!local.iter().any(|(label, _)| *label == "Download"));
    }
}
