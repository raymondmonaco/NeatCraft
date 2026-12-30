//! Reworked Official Weather Studio in ArtCraft Light & Dark:
//! Powered by Official Government & National Meteorological Agencies:
//! - NOAA / National Weather Service (Forecasts, Warnings, ASOS, Area Forecast Discussions)
//! - NOAA NCEP openGeo (Direct Live CONUS Base Reflectivity & Echo Tops WMS)
//! - NOAA NEXRAD 11-Frame Animated Loop + NESDIS GOES-East/West + MRMS 24h QPE
//! - NOAA Storm Prediction Center (Live Day 1/2 Convective Outlooks + Radar Polygon Overlay)
//! - NOAA National Hurricane Center (Active Tropical Cyclones)
//! - NOAA Aviation Weather Center (Worldwide Airport METAR & Official TAF)
//! - NOAA Space Weather Prediction Center (R/S/G Scales & Planetary Kp Index)
//! - MET Norway (Norwegian Meteorological Institute Global Official Forecasts)
//! - Environment & Climate Change Canada (MSC GeoMet 1km Radar WMS)
//! - NASA Earthdata GIBS (Suomi NPP VIIRS True Color Satellite WMTS)
//! - 5-Agency Numerical Models (NOAA GFS, NOAA HRRR, ECMWF IFS, DWD ICON, ECCC GEM)

use crate::app::App;
use crate::fsutil;
use crate::state::SavedLocation;
use crate::theme::*;
use crate::ui_home::trim;
use crate::weather;
use crate::weather_pro::{
    self, BasemapStyle, RadarLayer, SharedProWeather, TileCache, NEXRAD_LOOP_FRAMES,
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Shape, Stroke, StrokeKind};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherTab {
    Home,
    Radar,
    Flights,
    Alerts,
    Models,
    Ground,
    Sources,
    Locations,
}

impl WeatherTab {
    pub const ALL: [WeatherTab; 8] = [
        WeatherTab::Home,
        WeatherTab::Radar,
        WeatherTab::Flights,
        WeatherTab::Alerts,
        WeatherTab::Models,
        WeatherTab::Ground,
        WeatherTab::Sources,
        WeatherTab::Locations,
    ];
    pub fn label(self) -> &'static str {
        match self {
            WeatherTab::Home => "Dashboard",
            WeatherTab::Radar => "Radar & Satellite",
            WeatherTab::Flights => "Live Flights",
            WeatherTab::Alerts => "Alerts, SPC & NHC",
            WeatherTab::Models => "Soundings & Models",
            WeatherTab::Ground => "Aviation, Air & Space",
            WeatherTab::Sources => "Official Sources",
            WeatherTab::Locations => "Locations",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapLayoutMode {
    Single,
    Split,
    Quad,
}

pub struct WeatherUiState {
    pub pro: SharedProWeather,
    pub tiles: TileCache,
    pub tex_cache: HashMap<String, egui::TextureHandle>,
    pub tab: WeatherTab,
    pub flights: crate::ui_flights::FlightsUi,

    // Map & Official Radar controls (Interactive pan/zoom/multi-layer stack)
    pub map_lat: f64,
    pub map_lon: f64,
    pub map_zoom: u8,
    pub map_centered: bool,
    pub active_layers: Vec<RadarLayer>,
    pub secondary_layer: RadarLayer,
    pub basemap: BasemapStyle,
    pub layout_mode: MapLayoutMode,
    pub loop_playing: bool,
    pub frame_idx: usize,
    pub last_frame_tick: Instant,
    pub smooth_radar: bool,
    pub radar_opacity: f32,
    pub show_wind_particles: bool,
    pub show_spc_overlay: bool,
    pub show_map_labels: bool,
    pub show_borders_grid: bool,
    pub layers_drawer_open: bool,
    pub scroll_zoom_accum: f32,
    pub hover_lat_lon: Option<(f64, f64)>,
    pub custom_dbz_highlight: bool,
    pub dbz_min: u32,
    pub dbz_max: u32,

    // Draw-your-own storm track with ETAs
    pub track_drawing: bool,
    pub track_start: Option<(f64, f64)>,
    pub track_end: Option<(f64, f64)>,
    pub storm_speed_kmh: f64,

    // Models & Archive
    pub model_metric: usize, // 0 Temp, 1 Precip, 2 Wind
    pub archive_start: String,
    pub archive_end: String,
    pub alert_filter: String,
    pub loc_search: String,
    pub show_full_afd: bool,
}

impl Default for WeatherUiState {
    fn default() -> Self {
        let today = chrono::Local::now().date_naive();
        let a_end = (today - chrono::Duration::days(2)).format("%Y-%m-%d").to_string();
        let a_start = (today - chrono::Duration::days(16)).format("%Y-%m-%d").to_string();
        Self {
            pro: Arc::new(Mutex::new(weather_pro::ProWeatherData::default())),
            tiles: Arc::new(Mutex::new(HashMap::new())),
            tex_cache: HashMap::new(),
            tab: WeatherTab::Home,
            flights: Default::default(),
            map_lat: 39.8283,
            map_lon: -98.5795,
            map_zoom: 6,
            map_centered: false,
            active_layers: vec![RadarLayer::NoaaNexradLoop],
            secondary_layer: RadarLayer::NoaaGoesEastIr,
            basemap: BasemapStyle::Dark,
            layout_mode: MapLayoutMode::Single,
            loop_playing: true,
            frame_idx: NEXRAD_LOOP_FRAMES.len() - 1,
            last_frame_tick: Instant::now(),
            smooth_radar: true,
            radar_opacity: 0.85,
            show_wind_particles: true,
            show_spc_overlay: true,
            show_map_labels: true,
            show_borders_grid: false,
            layers_drawer_open: false,
            scroll_zoom_accum: 0.0,
            hover_lat_lon: None,
            custom_dbz_highlight: false,
            dbz_min: 45,
            dbz_max: 75,
            track_drawing: false,
            track_start: None,
            track_end: None,
            storm_speed_kmh: 65.0,
            model_metric: 0,
            archive_start: a_start,
            archive_end: a_end,
            alert_filter: String::new(),
            loc_search: String::new(),
            show_full_afd: false,
        }
    }
}

impl WeatherUiState {
    fn get_or_upload_tile(&mut self, ctx: &egui::Context, url: String) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.tex_cache.get(&url) {
            return Some(tex.clone());
        }
        if let Some(img) = weather_pro::request_tile(&self.tiles, url.clone()) {
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            let opts = if self.smooth_radar {
                egui::TextureOptions::LINEAR
            } else {
                egui::TextureOptions::NEAREST
            };
            let tex = ctx.load_texture(format!("wtile_{url}"), ci, opts);
            if self.tex_cache.len() > 240 {
                self.tex_cache.clear();
            }
            self.tex_cache.insert(url, tex.clone());
            return Some(tex);
        }
        None
    }
}

fn fmt_temp(c: f64, use_f: bool) -> String {
    crate::tray::temp_text(c, use_f)
}

fn compass(deg: f64) -> &'static str {
    const DIRS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    DIRS[((deg.rem_euclid(360.0) / 45.0).round() as usize) % 8]
}

/// Says that nothing is active only when the agency answered. No answer is not an all-clear.
fn nothing_active(ui: &mut egui::Ui, pro: &weather_pro::ProWeatherData, host: &str, all_clear: &str) {
    let source = pro.sources.iter().find(|s| s.host.ends_with(host));
    let (txt, col) = match source {
        Some(s) if s.online => (all_clear.to_string(), good()),
        Some(s) => (format!("Couldn't check: {} didn't answer. Choose Refresh Official to try again.", s.host), warn()),
        None if pro.loading => ("Checking…".to_string(), text_dim()),
        None => ("Not checked yet.".to_string(), text_dim()),
    };
    ui.label(RichText::new(txt).size(12.0).color(col));
}

/// For a section with nothing to show: still on its way, or it didn't arrive.
fn waiting(ui: &mut egui::Ui, pro: &weather_pro::ProWeatherData, what: &str) {
    if pro.loading || pro.fetched_at == 0 {
        ui.label(RichText::new(format!("Loading {what}…")).color(text_dim()));
    } else {
        ui.label(RichText::new(format!("Couldn't load {what}. Choose Refresh Official to try again.")).color(warn()));
    }
}

impl App {
    pub fn page_weather_studio(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let wdata = self.weather.lock().ok().and_then(|w| w.data.clone());
        let (cur_lat, cur_lon, cur_place) = match &wdata {
            Some(w) => (w.lat, w.lon, w.place.clone()),
            None => (
                if self.p.settings.weather_lat != 0.0 { self.p.settings.weather_lat } else { 39.8283 },
                if self.p.settings.weather_lon != 0.0 { self.p.settings.weather_lon } else { -98.5795 },
                if self.p.settings.weather_place.is_empty() { "Detecting location…".into() } else { self.p.settings.weather_place.clone() },
            ),
        };
        if !self.weather_ui.map_centered && cur_lat != 0.0 {
            self.weather_ui.map_lat = cur_lat;
            self.weather_ui.map_lon = cur_lon;
            self.weather_ui.map_centered = true;
        }
        // Auto-load live official meteorological agency data once per location
        let need_pro = self.weather_ui.pro.lock().map(|g| {
            !g.loading && (g.fetched_at == 0 || (g.last_lat - cur_lat).abs() > 0.05 || (g.last_lon - cur_lon).abs() > 0.05)
        }).unwrap_or(false);
        if need_pro && cur_lat != 0.0 {
            weather_pro::spawn_pro_refresh(self.weather_ui.pro.clone(), cur_lat, cur_lon);
        }

        let pro = self.weather_ui.pro.lock().map(|g| g.clone()).unwrap_or_default();
        let use_f = self.p.settings.weather_use_f;

        // Top Bar: Title, Place, Official Agency Badge, Alerts, Controls
        ui.horizontal(|ui| {
            ui.label(RichText::new("Weather Studio").size(24.0).strong());
            // The buttons on the right come first; a long place name gives way to them
            let room = (ui.available_width() - 380.0).max(60.0);
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(RichText::new(format!("· {cur_place}")).size(14.0).color(text_dim())).truncate()).on_hover_text(&cur_place);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, if pro.loading { "Updating…" } else { "Refresh Official" }, true).clicked() && !pro.loading {
                    weather::refresh(&self.weather, cur_lat, cur_lon, cur_place.clone());
                    weather_pro::spawn_pro_refresh(self.weather_ui.pro.clone(), cur_lat, cur_lon);
                }
                if ui.button(if use_f { "°F" } else { "°C" }).on_hover_text("Toggle Fahrenheit / Celsius").clicked() {
                    self.p.settings.weather_use_f = !use_f;
                    self.dirty = true;
                }
                let ym = self.p.settings.weather_storm_mode;
                if ui.selectable_label(ym, "Storm Mode").on_hover_text("High-contrast dark storm-tracking map & alert overlay style").clicked() {
                    self.p.settings.weather_storm_mode = !ym;
                    if self.p.settings.weather_storm_mode {
                        self.weather_ui.basemap = BasemapStyle::StormMode;
                    }
                    self.dirty = true;
                }
                if cur_lat != 0.0 && ui.button("★ Save Place").clicked() {
                    if self.p.settings.saved_locations.len() >= 2000 {
                        self.toast("Reached maximum of 2,000 saved locations.");
                    } else if !self.p.settings.saved_locations.iter().any(|l| (l.lat - cur_lat).abs() < 0.02 && (l.lon - cur_lon).abs() < 0.02) {
                        self.p.settings.saved_locations.push(SavedLocation {
                            name: cur_place.clone(),
                            lat: cur_lat,
                            lon: cur_lon,
                            pinned: false,
                        });
                        self.dirty = true;
                        self.toast(format!("Saved {cur_place} ({} saved).", self.p.settings.saved_locations.len()));
                    } else {
                        self.toast("Location is already in your saved list.");
                    }
                }
            });
        });

        if wdata.as_ref().is_some_and(|w| !w.source_short.is_empty()) || !pro.local_alerts.is_empty() || self.p.settings.weather_storm_mode {
            ui.horizontal_wrapped(|ui| {
                if let Some(wd) = &wdata {
                    if !wd.source_short.is_empty() {
                        badge(ui, &format!("OFFICIAL · {}", wd.source_short), good());
                    }
                }
                if !pro.local_alerts.is_empty() {
                    badge(ui, &if pro.local_alerts.len() == 1 { "1 ALERT".to_string() } else { format!("{} ALERTS", pro.local_alerts.len()) }, bad());
                }
                if self.p.settings.weather_storm_mode {
                    badge(ui, "STORM MODE", warn());
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            // Tight enough for every tab to fit on one line at the default window size.
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding.x = 7.0;
            for t in WeatherTab::ALL {
                let lbl = match t {
                    WeatherTab::Locations => format!("{} ({})", t.label(), self.p.settings.saved_locations.len()),
                    WeatherTab::Sources => {
                        let online = pro.sources.iter().filter(|s| s.online).count();
                        if pro.sources.is_empty() {
                            t.label().to_string()
                        } else {
                            format!("{} ({online}/{})", t.label(), pro.sources.iter().filter(|s| !s.on_demand).count())
                        }
                    }
                    _ => t.label().to_string(),
                };
                if ui.selectable_label(self.weather_ui.tab == t, lbl).clicked() {
                    self.weather_ui.tab = t;
                }
            }
        });
        ui.add_space(6.0);

        match self.weather_ui.tab {
            WeatherTab::Home => self.wtab_home(ui, wdata.as_ref(), &pro, use_f),
            WeatherTab::Radar => self.wtab_radar(ui, ctx, wdata.as_ref(), &pro),
            WeatherTab::Flights => self.wtab_flights(ui, (cur_lat, cur_lon)),
            WeatherTab::Alerts => self.wtab_alerts(ui, &pro),
            WeatherTab::Models => self.wtab_models(ui, &pro, cur_lat, cur_lon, use_f),
            WeatherTab::Ground => self.wtab_ground(ui, &pro, use_f),
            WeatherTab::Sources => self.wtab_sources(ui, wdata.as_ref(), &pro),
            WeatherTab::Locations => self.wtab_locations(ui),
        }
    }

    // ------------------------------------------------------------ Tab 1: Official Dashboard

    fn wtab_home(&mut self, ui: &mut egui::Ui, wdata: Option<&weather::Weather>, pro: &weather_pro::ProWeatherData, use_f: bool) {
        egui::ScrollArea::vertical().id_salt("w_home_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            // Active NWS severe alert strip if present
            if let Some(top_alert) = pro.local_alerts.first() {
                egui::Frame::new()
                    .fill(with_alpha(bad(), if is_dark() { 65 } else { 28 }))
                    .corner_radius(CornerRadius::same(6))
                    .stroke(Stroke::new(1.0_f32, bad()))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        fill_width(ui);
                        ui.horizontal(|ui| {
                            badge(ui, &top_alert.severity.to_uppercase(), bad());
                            ui.label(RichText::new(&top_alert.event).strong().color(readable_on(bad(), lerp_color(bg(), bad(), 0.3))));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("View Alerts ›").clicked() {
                                    self.weather_ui.tab = WeatherTab::Alerts;
                                }
                            });
                        });
                        ui.label(RichText::new(&top_alert.headline).size(12.0));
                    });
                ui.add_space(8.0);
            }

            let Some(wd) = wdata else {
                vpanel(ui, |ui| {
                    fill_width(ui);
                    match self.weather.lock().ok().filter(|g| !g.loading).and_then(|g| g.error.clone()) {
                        Some(e) => ui.label(RichText::new(format!("{e} Choose Refresh Official to try again.")).color(warn())),
                        None => ui.label(RichText::new("Connecting to official NOAA / NWS and national meteorological agencies…").color(text_dim())),
                    };
                });
                return;
            };

            // Official Provenance Strip
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    badge(ui, "OFFICIAL FEED", good());
                    ui.label(RichText::new(if wd.source.is_empty() { "Official Meteorological Agency" } else { &wd.source }).size(12.0).strong());
                    if !wd.radar_station.is_empty() {
                        ui.label(RichText::new(format!("· NEXRAD Site {}", wd.radar_station)).size(11.5).color(text_dim()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if text_link(ui, "Inspect All Official Sources ›").clicked() {
                            self.weather_ui.tab = WeatherTab::Sources;
                        }
                    });
                });
            });
            ui.add_space(8.0);

            let c = &wd.current;
            // Top KPI Strip (4 ArtCraft cards)
            let gap = 10.0;
            let cw = (w - gap * 3.0) / 4.0 - 30.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                // Card 1: Current Temp
                vpanel(ui, |ui| {
                    ui.set_width(cw);
                    ui.label(RichText::new("OFFICIAL OBSERVATION").size(11.0).color(text_faint()));
                    ui.label(RichText::new(fmt_temp(c.temp, use_f)).size(30.0).strong());
                    ui.label(RichText::new(format!("{} · Feels {}", weather::describe(c.code), fmt_temp(c.feels, use_f))).size(12.0).color(text_dim()));
                });
                // Card 2: Wind & Pressure
                vpanel(ui, |ui| {
                    ui.set_width(cw);
                    ui.label(RichText::new("WIND & BAROMETER").size(11.0).color(text_faint()));
                    ui.label(RichText::new(format!("{} {}", weather::fmt_wind(c.wind, use_f), compass(c.wind_dir))).size(22.0).strong());
                    ui.label(RichText::new(format!("{:.0} hPa · Vis {}", c.pressure, if use_f { format!("{:.1} mi", c.visibility_km * 0.621371) } else { format!("{:.1} km", c.visibility_km) })).size(12.0).color(text_dim()));
                });
                // Card 3: Moisture & Sky
                vpanel(ui, |ui| {
                    ui.set_width(cw);
                    ui.label(RichText::new("MOISTURE & DEWPOINT").size(11.0).color(text_faint()));
                    ui.label(RichText::new(format!("{:.0}% RH", c.humidity)).size(22.0).strong());
                    ui.label(RichText::new(format!("Dew {} · Cloud {:.0}%", fmt_temp(c.dew_point, use_f), c.cloud)).size(12.0).color(text_dim()));
                });
                // Card 4: Air Quality & NOAA Space Weather
                vpanel(ui, |ui| {
                    ui.set_width(cw);
                    ui.label(RichText::new("AIR QUALITY & SPACE WX").size(11.0).color(text_faint()));
                    if let Some(aq) = &pro.aqi {
                        let (cat, rgb_c) = aq.category();
                        ui.label(RichText::new(format!("AQI {:.0} ({cat})", aq.us_aqi)).size(20.0).strong().color(readable(Color32::from_rgb(rgb_c[0], rgb_c[1], rgb_c[2]))));
                        let extra = pro
                            .space
                            .as_ref()
                            .map(|sp| format!("NOAA SWPC Kp {:.1} · G{}", sp.kp_latest, sp.g_scale))
                            .unwrap_or_else(|| format!("PM2.5 {:.1} µg/m³", aq.pm25));
                        ui.label(RichText::new(extra).size(12.0).color(text_dim()));
                    } else if let Some(sp) = &pro.space {
                        ui.label(RichText::new(format!("Kp {:.2} (G{})", sp.kp_latest, sp.g_scale)).size(20.0).strong().color(accent()));
                        ui.label(RichText::new("NOAA Space Weather live").size(12.0).color(text_dim()));
                    } else {
                        waiting(ui, pro, "air quality");
                    }
                });
            });

            // Official NOAA/NWS Meteorologist Written Forecast (US locations)
            if !wd.detailed_periods.is_empty() {
                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    ui.horizontal(|ui| {
                        section_title(ui, &format!("Official NOAA / NWS Meteorologist Forecast ({})", wd.office));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pro.afd.is_some() && text_link(ui, "Read Full Area Forecast Discussion (AFD) ›").clicked() {
                                self.weather_ui.tab = WeatherTab::Alerts;
                            }
                        });
                    });
                    for p in wd.detailed_periods.iter().take(4) {
                        ui.horizontal(|ui| {
                            left_label(ui, 118.0, RichText::new(&p.name).strong().color(accent()));
                            left_label(ui, 56.0, RichText::new(fmt_temp(p.temp_c, use_f)).strong());
                            left_label(ui, 92.0, RichText::new(&p.wind).size(11.5).color(text_dim()));
                            if p.precip_prob > 0.0 {
                                badge(ui, &format!("☂ {:.0}%", p.precip_prob), Color32::from_rgb(18, 194, 185));
                            }
                            ui.label(RichText::new(&p.short_forecast).size(12.0));
                        });
                        if !p.detailed_forecast.is_empty() {
                            ui.label(RichText::new(&p.detailed_forecast).size(11.5).color(text_dim()));
                        }
                        ui.add_space(4.0);
                    }
                });
            }

            ui.add_space(10.0);
            // Hourly Temperature & Precipitation Probability spline chart
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Next 24 Hours · Official Hourly Temperature & Precipitation Probability");
                let temps: Vec<f32> = wd.hours.iter().take(24).map(|h| if use_f { (h.temp * 9.0 / 5.0 + 32.0) as f32 } else { h.temp as f32 }).collect();
                let rains: Vec<f32> = wd.hours.iter().take(24).map(|h| h.rain as f32).collect();
                let max_t = temps.iter().copied().fold(10.0_f32, f32::max) + 5.0;
                let (gr, _) = ui.allocate_exact_size(vec2(w - 56.0, 120.0), Sense::hover());
                dot_matrix_well(ui.painter(), gr);
                let inner = gr.shrink(6.0);
                neatcraft_spline(ui.painter(), inner, &rains, 100.0, Color32::from_rgb(18, 194, 185), true, false);
                neatcraft_spline(ui.painter(), inner, &temps, max_t.max(40.0), Color32::from_rgb(245, 166, 35), false, true);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    badge(ui, "Temperature", Color32::from_rgb(245, 166, 35));
                    badge(ui, "Precip %", Color32::from_rgb(18, 194, 185));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if text_link(ui, "Open Live NOAA / ECCC / NASA Radar ›").clicked() {
                            self.weather_ui.tab = WeatherTab::Radar;
                        }
                    });
                });
            });

            ui.add_space(10.0);
            // 7-Day Forecast + Astronomy / Stargazing
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width((w * 0.62 - 24.0).max(340.0));
                    section_title(ui, "7-Day Official Extended Forecast");
                    for d in &wd.days {
                        ui.horizontal(|ui| {
                            left_label(ui, 92.0, RichText::new(chrono::NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").map(|x| x.format("%a %b %-d").to_string()).unwrap_or_else(|_| d.date.clone())).strong());
                            left_label(ui, 130.0, RichText::new(weather::describe(d.code)).size(12.0).color(text_dim()));
                            left_label(ui, 72.0, RichText::new(format!("☂ {:.0}%", d.rain)).size(12.0).color(readable(Color32::from_rgb(18, 194, 185))));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(format!("{} / {}", fmt_temp(d.max, use_f), fmt_temp(d.min, use_f))).strong());
                                ui.label(RichText::new(format!("Wind {}", weather::fmt_wind(d.wind, use_f))).size(11.0).color(text_faint()));
                            });
                        });
                    }
                });
                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "NOAA Astronomy & Stargazing");
                    let (phase, illum) = weather::moon_phase(fsutil::now_secs());
                    ui.label(RichText::new(format!("Moon: {} ({:.0}% illuminated)", weather::moon_name(phase), illum * 100.0)).strong());
                    if let Some(d0) = wd.days.first() {
                        let sr = d0.sunrise.split('T').nth(1).unwrap_or(&d0.sunrise);
                        let ss = d0.sunset.split('T').nth(1).unwrap_or(&d0.sunset);
                        ui.label(RichText::new(format!("Sunrise {sr} · Sunset {ss}")).size(12.0).color(text_dim()));
                    }
                    if let Some(h0) = wd.hours.first() {
                        let sky = weather::sky(h0);
                        ui.add_space(4.0);
                        ui.label(format!("Stargazing Score: {}/5 ({})", sky.score, weather::rating_word(sky.score)));
                        ui.label(RichText::new(format!("Seeing {}/5 · Transparency {}/5", sky.seeing, sky.transparency)).size(11.5).color(text_dim()));
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ Tab 2: Official Radar & Satellite (Interactive Controls)

    fn render_radar_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: Rect,
        layers: &[RadarLayer],
        pane_id: u8,
        pro: &weather_pro::ProWeatherData,
        home_ll: (f64, f64),
        wind_spd: f64,
        wind_dir: f64,
        show_gmaps_hud: bool,
    ) {
        // Compute floating HUD rects up-front so pointer events over controls never trigger map drag/zoom
        let layers_btn_rect = Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 56.0), vec2(118.0, 44.0));
        let drawer_h = (rect.height() - 124.0).clamp(240.0, 395.0);
        let drawer_rect = Rect::from_min_size(
            pos2(rect.left() + 12.0, (layers_btn_rect.top() - drawer_h - 8.0).max(rect.top() + 44.0)),
            vec2(296.0_f32.min(rect.width() - 24.0), drawer_h),
        );
        let zoom_stack_rect = Rect::from_min_size(pos2(rect.right() - 48.0, rect.bottom() - 150.0), vec2(36.0, 138.0));
        let top_chips_rect = Rect::from_min_size(pos2(rect.left() + 10.0, rect.top() + 8.0), vec2((rect.width() - 196.0).max(160.0), 34.0));

        let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
        let over_hud = show_gmaps_hud
            && pointer_pos.map_or(false, |pt| {
                layers_btn_rect.contains(pt)
                    || zoom_stack_rect.contains(pt)
                    || top_chips_rect.contains(pt)
                    || (self.weather_ui.layers_drawer_open && drawer_rect.contains(pt))
            });

        let resp = ui.interact(rect, ui.id().with(("radar_pane", pane_id, rect.left() as i32)), Sense::click_and_drag());
        name_field(&resp, "Weather map. The arrow keys move it, plus and minus zoom.");
        keep_arrows(ui, &resp);
        let p = ui.painter_at(rect);
        let bg = if self.weather_ui.basemap == BasemapStyle::Light || self.weather_ui.basemap == BasemapStyle::Terrain {
            Color32::from_rgb(220, 228, 236)
        } else {
            Color32::from_rgb(16, 20, 28)
        };
        p.rect_filled(rect, CornerRadius::same(6), bg);

        let zoom = self.weather_ui.map_zoom;
        let (cx_t, cy_t) = weather_pro::lat_lon_to_tile(self.weather_ui.map_lat, self.weather_ui.map_lon, zoom);
        let tile_px = 256.0_f64;

        // Track live cursor lat/lon for Interactive coordinate readout
        if resp.hovered() && !over_hud {
            if let Some(pt) = pointer_pos {
                let tx = cx_t + ((pt.x - rect.center().x) as f64) / tile_px;
                let ty = cy_t + ((pt.y - rect.center().y) as f64) / tile_px;
                self.weather_ui.hover_lat_lon = Some(weather_pro::tile_to_lat_lon(tx, ty, zoom));
            }
            // tactile cursor (Grab / Grabbing / Crosshair)
            let cur_icon = if self.weather_ui.track_drawing {
                egui::CursorIcon::Crosshair
            } else if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            };
            ctx.set_cursor_icon(cur_icon);

            // Scroll-wheel & trackpad pinch zoom anchored toward cursor
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y + (i.zoom_delta() - 1.0) * 180.0);
            if scroll_y.abs() > 0.5 {
                self.weather_ui.scroll_zoom_accum += scroll_y;
                if self.weather_ui.scroll_zoom_accum.abs() >= 28.0 {
                    let step: i32 = if self.weather_ui.scroll_zoom_accum > 0.0 { 1 } else { -1 };
                    self.weather_ui.scroll_zoom_accum = 0.0;
                    let new_z = (zoom as i32 + step).clamp(3, 12) as u8;
                    if new_z != zoom {
                        let (dx_px, dy_px) = pointer_pos
                            .map(|pt| ((pt.x - rect.center().x) as f64, (pt.y - rect.center().y) as f64))
                            .unwrap_or((0.0, 0.0));
                        let (nl, nlo) = weather_pro::zoom_toward_cursor(
                            self.weather_ui.map_lat,
                            self.weather_ui.map_lon,
                            zoom,
                            new_z,
                            dx_px,
                            dy_px,
                        );
                        self.weather_ui.map_lat = nl;
                        self.weather_ui.map_lon = nlo;
                        self.weather_ui.map_zoom = new_z;
                    }
                }
            }

        }
        // The keys work when the keyboard is on the map, or the pointer is and nothing else has them
        let on_map = resp.has_focus() || resp.hovered() && !over_hud && ui.memory(|m| m.focused().is_none());
        if on_map && !ui.input(|i| i.modifiers.command) {
            let (mut pan_x, mut pan_y, mut kz) = (0.0_f64, 0.0_f64, 0i32);
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) { pan_x -= 90.0; }
                if i.key_pressed(egui::Key::ArrowRight) { pan_x += 90.0; }
                if i.key_pressed(egui::Key::ArrowUp) { pan_y -= 90.0; }
                if i.key_pressed(egui::Key::ArrowDown) { pan_y += 90.0; }
                if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) { kz += 1; }
                if i.key_pressed(egui::Key::Minus) { kz -= 1; }
            });
            if pan_x != 0.0 || pan_y != 0.0 {
                let (nl, nlo) = weather_pro::tile_to_lat_lon(cx_t + pan_x / tile_px, cy_t + pan_y / tile_px, zoom);
                self.weather_ui.map_lat = nl.clamp(-78.0, 78.0);
                self.weather_ui.map_lon = nlo.clamp(-179.5, 179.5);
            }
            if kz != 0 {
                self.weather_ui.map_zoom = (self.weather_ui.map_zoom as i32 + kz).clamp(3, 12) as u8;
            }
        }

        // Click-and-drag panning
        if resp.dragged() && !over_hud && !self.weather_ui.track_drawing {
            let delta = resp.drag_delta();
            let new_cx = cx_t - (delta.x as f64) / tile_px;
            let new_cy = cy_t - (delta.y as f64) / tile_px;
            let (nl, nlo) = weather_pro::tile_to_lat_lon(new_cx, new_cy, zoom);
            self.weather_ui.map_lat = nl.clamp(-78.0, 78.0);
            self.weather_ui.map_lon = nlo.clamp(-179.5, 179.5);
        }

        // Double-click to zoom in toward clicked location
        if resp.double_clicked() && !over_hud && !self.weather_ui.track_drawing {
            let new_z = (self.weather_ui.map_zoom + 1).min(12);
            if new_z != self.weather_ui.map_zoom {
                let (dx_px, dy_px) = resp
                    .interact_pointer_pos()
                    .map(|pt| ((pt.x - rect.center().x) as f64, (pt.y - rect.center().y) as f64))
                    .unwrap_or((0.0, 0.0));
                let (nl, nlo) = weather_pro::zoom_toward_cursor(
                    self.weather_ui.map_lat,
                    self.weather_ui.map_lon,
                    self.weather_ui.map_zoom,
                    new_z,
                    dx_px,
                    dy_px,
                );
                self.weather_ui.map_lat = nl;
                self.weather_ui.map_lon = nlo;
                self.weather_ui.map_zoom = new_z;
            }
        }

        // Draw-your-own storm track click handler
        if self.weather_ui.track_drawing && resp.clicked() && !over_hud {
            if let Some(pt) = resp.interact_pointer_pos() {
                let tx = cx_t + ((pt.x - rect.center().x) as f64) / tile_px;
                let ty = cy_t + ((pt.y - rect.center().y) as f64) / tile_px;
                let ll = weather_pro::tile_to_lat_lon(tx, ty, zoom);
                if self.weather_ui.track_start.is_none() || self.weather_ui.track_end.is_some() {
                    self.weather_ui.track_start = Some(ll);
                    self.weather_ui.track_end = None;
                } else {
                    self.weather_ui.track_end = Some(ll);
                }
            }
        }

        // Recompute center tile coordinates after any interaction this frame
        let zoom = self.weather_ui.map_zoom;
        let (cx_t, cy_t) = weather_pro::lat_lon_to_tile(self.weather_ui.map_lat, self.weather_ui.map_lon, zoom);
        let half_x = (rect.width() as f64 / tile_px / 2.0).ceil() as i64 + 1;
        let half_y = (rect.height() as f64 / tile_px / 2.0).ceil() as i64 + 1;
        let base_tx = cx_t.floor() as i64;
        let base_ty = cy_t.floor() as i64;
        let max_tile = (1i64 << zoom) - 1;

        let ov_alpha = (self.weather_ui.radar_opacity.clamp(0.15, 1.0) * 255.0) as u8;
        let ov_tint = if self.weather_ui.custom_dbz_highlight {
            Color32::from_rgba_unmultiplied(255, 120, 220, ov_alpha)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, ov_alpha)
        };

        // Render basemap + all active stacked weather layers + optional borders/labels
        for dy in -half_y..=half_y {
            let ty = base_ty + dy;
            if ty < 0 || ty > max_tile {
                continue;
            }
            for dx in -half_x..=half_x {
                let tx = base_tx + dx;
                let px0 = rect.center().x + ((tx as f64 - cx_t) * tile_px) as f32;
                let py0 = rect.center().y + ((ty as f64 - cy_t) * tile_px) as f32;
                let tr = Rect::from_min_size(pos2(px0, py0), vec2(tile_px as f32, tile_px as f32));
                if !tr.intersects(rect) {
                    continue;
                }
                let bm_url = weather_pro::basemap_tile_url(self.weather_ui.basemap, zoom, tx, ty);
                if let Some(tex) = self.weather_ui.get_or_upload_tile(ctx, bm_url) {
                    p.image(tex.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                for &layer in layers {
                    if let Some(ov_url) = weather_pro::overlay_tile_url(layer, zoom, tx, ty, self.weather_ui.frame_idx) {
                        if let Some(tex) = self.weather_ui.get_or_upload_tile(ctx, ov_url) {
                            p.image(tex.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ov_tint);
                        }
                    }
                }
                if self.weather_ui.show_map_labels {
                    if let Some(lbl_url) = weather_pro::basemap_labels_url(self.weather_ui.basemap, zoom, tx, ty) {
                        if let Some(tex) = self.weather_ui.get_or_upload_tile(ctx, lbl_url) {
                            p.image(tex.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                    }
                }
            }
        }

        let to_screen = |lat: f64, lon: f64| {
            let (tx, ty) = weather_pro::lat_lon_to_tile(lat, lon, zoom);
            pos2(
                rect.center().x + ((tx - cx_t) * tile_px) as f32,
                rect.center().y + ((ty - cy_t) * tile_px) as f32,
            )
        };

        // Official NOAA SPC Day 1 Convective Outlook Polygon Overlay
        if self.weather_ui.show_spc_overlay && !pro.spc_day1.is_empty() {
            for area in &pro.spc_day1 {
                let col = Color32::from_rgb(area.color[0], area.color[1], area.color[2]);
                let stroke = Stroke::new(1.8_f32, with_alpha(col, 215));
                for ring in &area.polygons {
                    let pts: Vec<egui::Pos2> = ring.iter().map(|(la, lo)| to_screen(*la, *lo)).collect();
                    if pts.len() >= 3 {
                        p.add(Shape::closed_line(pts, stroke));
                    }
                }
            }
        }

        // Optional lat/lon graticule grid
        if self.weather_ui.show_borders_grid {
            let grid_c = with_alpha(Color32::WHITE, if self.weather_ui.basemap == BasemapStyle::Light { 45 } else { 30 });
            for i in 1..4 {
                let x = rect.left() + rect.width() * i as f32 / 4.0;
                let y = rect.top() + rect.height() * i as f32 / 4.0;
                p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0_f32, grid_c));
                p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0_f32, grid_c));
            }
        }

        // Animated wind particles driven by live wind speed & direction
        if self.weather_ui.show_wind_particles && !reduce_motion() {
            let t = self.t0.elapsed().as_secs_f32();
            let rad = (wind_dir as f32 + 180.0).to_radians();
            let spd = ((wind_spd as f32) * 1.4).clamp(14.0, 90.0);
            let vx = rad.sin() * spd;
            let vy = -rad.cos() * spd;
            let pcol = if self.p.settings.weather_storm_mode {
                Color32::from_rgba_unmultiplied(255, 224, 96, 175)
            } else {
                Color32::from_rgba_unmultiplied(120, 224, 255, 160)
            };
            for i in 0..28 {
                let seed_x = ((i * 73 + 19) % 100) as f32 / 100.0;
                let seed_y = ((i * 41 + 37) % 100) as f32 / 100.0;
                let x = rect.left() + ((seed_x * rect.width() + vx * t) % rect.width() + rect.width()) % rect.width();
                let y = rect.top() + ((seed_y * rect.height() + vy * t) % rect.height() + rect.height()) % rect.height();
                let tail = pos2(x - vx * 0.22, y - vy * 0.22);
                p.line_segment([tail, pos2(x, y)], Stroke::new(1.5_f32, pcol));
            }
        }

        // Draw-your-own storm track cone & ETA labels
        if let Some((la1, lo1)) = self.weather_ui.track_start {
            let p1 = to_screen(la1, lo1);
            p.circle_filled(p1, 5.0, Color32::from_rgb(255, 196, 40));
            if let Some((la2, lo2)) = self.weather_ui.track_end {
                let p2 = to_screen(la2, lo2);
                let dist_km = weather_pro::haversine_km(la1, lo1, la2, lo2);
                let eta_mins = (dist_km / self.weather_ui.storm_speed_kmh.max(5.0) * 60.0).round() as i64;
                let col = Color32::from_rgb(255, 92, 68);
                p.line_segment([p1, p2], Stroke::new(2.5_f32, col));
                p.circle_filled(p2, 5.0, col);
                let mid = pos2((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
                let eta_txt = format!("{dist_km:.1} km · ETA +{eta_mins} min");
                let g = p.layout_no_wrap(eta_txt, FontId::proportional(11.5), Color32::WHITE);
                let bg_r = Rect::from_center_size(mid - vec2(0.0, 14.0), g.size() + vec2(12.0, 6.0));
                p.rect_filled(bg_r, CornerRadius::same(4), Color32::from_rgba_unmultiplied(18, 22, 30, 220));
                p.galley(bg_r.center() - g.size() * 0.5, g, Color32::WHITE);
            }
        }

        // Interactive blue location dot pinned to the active city's real coordinates
        let home_pt = to_screen(home_ll.0, home_ll.1);
        if rect.contains(home_pt) {
            p.circle_filled(home_pt, 12.0, with_alpha(accent(), 52));
            p.circle_filled(home_pt, 6.5, Color32::WHITE);
            p.circle_filled(home_pt, 4.5, accent());
        }

        // Top-right official agency provenance pill
        let agency_txt = match layers.len() {
            0 => self.weather_ui.basemap.label(),
            1 => layers[0].agency_badge(),
            _ => "MULTI-AGENCY STACK",
        };
        let src_r = Rect::from_min_size(pos2(rect.right() - 172.0, rect.top() + 8.0), vec2(164.0, 24.0));
        p.rect_filled(src_r, CornerRadius::same(5), Color32::from_rgba_unmultiplied(12, 48, 34, 220));
        p.text(src_r.center(), Align2::CENTER_CENTER, agency_txt, FontId::proportional(10.5), Color32::from_rgb(125, 240, 175));

        if !show_gmaps_hud {
            // Compact label pill for Split/Quad sub-panes
            let lbl = layers.first().map(|l| l.label()).unwrap_or("Base Map");
            let badge_r = Rect::from_min_size(rect.left_top() + vec2(8.0, 8.0), vec2(215.0, 22.0));
            p.rect_filled(badge_r, CornerRadius::same(4), Color32::from_rgba_unmultiplied(12, 16, 24, 210));
            p.text(badge_r.center(), Align2::CENTER_CENTER, lbl, FontId::proportional(11.0), Color32::WHITE);
        } else {
            // Reflectivity dBZ legend cleanly to the right of the bottom-left Layers button
            let leg_bg = Rect::from_min_size(pos2(layers_btn_rect.right() + 10.0, rect.bottom() - 36.0), vec2(198.0, 24.0));
            p.rect_filled(leg_bg, CornerRadius::same(5), Color32::from_rgba_unmultiplied(16, 20, 28, 210));
            let leg = Rect::from_min_size(pos2(leg_bg.left() + 6.0, leg_bg.top() + 4.0), vec2(186.0, 16.0));
            let cols = [
                Color32::from_rgb(64, 210, 236),
                Color32::from_rgb(48, 210, 78),
                Color32::from_rgb(245, 224, 48),
                Color32::from_rgb(245, 132, 36),
                Color32::from_rgb(228, 42, 48),
                Color32::from_rgb(210, 62, 220),
            ];
            let seg_w = leg.width() / cols.len() as f32;
            for (i, c) in cols.iter().enumerate() {
                let sr = Rect::from_min_size(pos2(leg.left() + i as f32 * seg_w, leg.top()), vec2(seg_w, 5.0));
                p.rect_filled(sr, CornerRadius::ZERO, *c);
            }
            let d_lbl = if self.weather_ui.custom_dbz_highlight {
                format!("Highlight {}-{} dBZ", self.weather_ui.dbz_min, self.weather_ui.dbz_max)
            } else {
                "15   30   45   55   65+ dBZ".into()
            };
            p.text(pos2(leg.left(), leg.bottom() + 1.0), Align2::LEFT_BOTTOM, d_lbl, FontId::proportional(9.5), Color32::WHITE);

            // Dynamic Scale Bar & Live Coordinates (bottom-right, left of zoom stack)
            let mpp = weather_pro::meters_per_pixel(self.weather_ui.map_lat, zoom);
            let target_m = mpp * 84.0;
            let nice_steps = [1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0, 50_000.0, 100_000.0, 200_000.0, 500_000.0, 1_000_000.0, 2_000_000.0];
            let bar_m = nice_steps.iter().copied().find(|&s| s >= target_m * 0.65).unwrap_or(1_000_000.0);
            let bar_px = (bar_m / mpp).clamp(44.0, 118.0) as f32;
            let km = bar_m / 1000.0;
            let mi = km * 0.621371;
            let coord_s = self
                .weather_ui
                .hover_lat_lon
                .map(|(la, lo)| format!("{:.2}°{}, {:.2}°{}", la.abs(), if la >= 0.0 { "N" } else { "S" }, lo.abs(), if lo >= 0.0 { "E" } else { "W" }))
                .unwrap_or_else(|| format!("{:.2}°, {:.2}°", self.weather_ui.map_lat, self.weather_ui.map_lon));
            let scale_pill = Rect::from_min_size(pos2(zoom_stack_rect.left() - 236.0, rect.bottom() - 36.0), vec2(226.0, 24.0));
            if scale_pill.left() > leg_bg.right() + 6.0 {
                p.rect_filled(scale_pill, CornerRadius::same(5), Color32::from_rgba_unmultiplied(16, 20, 28, 210));
                let sx0 = scale_pill.left() + 8.0;
                let sy = scale_pill.bottom() - 6.0;
                let sb_w = bar_px.min(68.0);
                let sc = Stroke::new(1.6_f32, Color32::WHITE);
                p.line_segment([pos2(sx0, sy - 4.0), pos2(sx0, sy)], sc);
                p.line_segment([pos2(sx0, sy), pos2(sx0 + sb_w, sy)], sc);
                p.line_segment([pos2(sx0 + sb_w, sy), pos2(sx0 + sb_w, sy - 4.0)], sc);
                p.text(
                    pos2(sx0 + sb_w * 0.5, sy - 5.0),
                    Align2::CENTER_BOTTOM,
                    format!("{km:.0} km / {mi:.0} mi"),
                    FontId::proportional(9.5),
                    Color32::WHITE,
                );
                p.text(
                    pos2(scale_pill.right() - 8.0, scale_pill.center().y),
                    Align2::RIGHT_CENTER,
                    coord_s,
                    FontId::proportional(10.0),
                    Color32::from_rgb(196, 212, 232),
                );
            }
        }

        p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, if self.p.settings.weather_storm_mode { warn() } else { card_border() }), StrokeKind::Inside);

        if !show_gmaps_hud {
            return;
        }

        // ---- Floating HUD Controls (interactive overlay widgets) ----
        let hud_bg = if is_dark() { Color32::from_rgba_unmultiplied(24, 28, 36, 242) } else { Color32::from_rgba_unmultiplied(252, 253, 255, 244) };
        let hud_fg = if is_dark() { Color32::from_rgb(236, 240, 246) } else { Color32::from_rgb(30, 36, 46) };
        let hud_border = if is_dark() { Color32::from_rgb(64, 72, 86) } else { Color32::from_rgb(206, 214, 226) };

        // 1. Top-Left Active Layer Chips (removable with one click, plus "+ Add Layer")
        let mut remove_layer: Option<RadarLayer> = None;
        let mut chips_ui = ui.new_child(egui::UiBuilder::new().max_rect(top_chips_rect));
        chips_ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            for &l in &self.weather_ui.active_layers {
                let chip = egui::Button::new(RichText::new(format!("{}  ×", l.label())).size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgba_unmultiplied(22, 30, 44, 224))
                    .stroke(Stroke::new(1.0_f32, with_alpha(accent(), 180)))
                    .corner_radius(CornerRadius::same(12));
                if ui.add(chip).on_hover_text("Click to remove this layer").clicked() {
                    remove_layer = Some(l);
                }
            }
            if self.weather_ui.show_spc_overlay {
                let chip = egui::Button::new(RichText::new("SPC Outlooks  ×").size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgba_unmultiplied(54, 38, 16, 224))
                    .stroke(Stroke::new(1.0_f32, warn()))
                    .corner_radius(CornerRadius::same(12));
                if ui.add(chip).on_hover_text("Click to hide SPC Severe Outlooks").clicked() {
                    self.weather_ui.show_spc_overlay = false;
                }
            }
            let add_btn = egui::Button::new(RichText::new("+ Layers").size(11.0).strong().color(hud_fg))
                .fill(hud_bg)
                .stroke(Stroke::new(1.0_f32, hud_border))
                .corner_radius(CornerRadius::same(12));
            if ui.add(add_btn).on_hover_text("Add or remove map layers & basemaps").clicked() {
                self.weather_ui.layers_drawer_open = !self.weather_ui.layers_drawer_open;
            }
        });
        if let Some(rl) = remove_layer {
            self.weather_ui.active_layers.retain(|x| *x != rl);
        }

        // 2. Bottom-Left Interactive "Layers" Card Button
        let active_count = self.weather_ui.active_layers.len()
            + usize::from(self.weather_ui.show_spc_overlay)
            + usize::from(self.weather_ui.show_wind_particles);
        let mut lbtn_ui = ui.new_child(egui::UiBuilder::new().max_rect(layers_btn_rect));
        let lbtn_resp = lbtn_ui.allocate_rect(layers_btn_rect, Sense::click());
        let lbtn_resp = named_on(lbtn_resp, egui::WidgetType::Button, format!("Layers, {active_count} active"), self.weather_ui.layers_drawer_open).on_hover_cursor(egui::CursorIcon::PointingHand);
        let lp = lbtn_ui.painter();
        let lbg = if self.weather_ui.layers_drawer_open {
            accent_fill()
        } else if lbtn_resp.hovered() {
            if is_dark() { Color32::from_rgb(38, 44, 56) } else { Color32::from_rgb(240, 245, 252) }
        } else {
            hud_bg
        };
        let lfg = if self.weather_ui.layers_drawer_open { Color32::WHITE } else { hud_fg };
        lp.rect_filled(layers_btn_rect, CornerRadius::same(8), lbg);
        lp.rect_stroke(layers_btn_rect, CornerRadius::same(8), Stroke::new(1.5_f32, if self.weather_ui.layers_drawer_open { accent() } else { hud_border }), StrokeKind::Inside);
        // Draw Interactive stacked diamond layers glyph on left side of button
        let ic = pos2(layers_btn_rect.left() + 20.0, layers_btn_rect.center().y);
        let top_d = vec![pos2(ic.x, ic.y - 9.0), pos2(ic.x + 10.0, ic.y - 4.0), pos2(ic.x, ic.y + 1.0), pos2(ic.x - 10.0, ic.y - 4.0)];
        lp.add(Shape::closed_line(top_d, Stroke::new(1.6_f32, lfg)));
        lp.add(Shape::line(vec![pos2(ic.x - 10.0, ic.y + 1.0), pos2(ic.x, ic.y + 6.0), pos2(ic.x + 10.0, ic.y + 1.0)], Stroke::new(1.5_f32, lfg)));
        lp.add(Shape::line(vec![pos2(ic.x - 10.0, ic.y + 5.5), pos2(ic.x, ic.y + 10.5), pos2(ic.x + 10.0, ic.y + 5.5)], Stroke::new(1.5_f32, lfg)));
        lp.text(pos2(layers_btn_rect.left() + 38.0, layers_btn_rect.center().y - 6.0), Align2::LEFT_CENTER, "Layers", FontId::proportional(12.5), lfg);
        lp.text(
            pos2(layers_btn_rect.left() + 38.0, layers_btn_rect.center().y + 8.0),
            Align2::LEFT_CENTER,
            format!("{active_count} active"),
            FontId::proportional(10.0),
            if self.weather_ui.layers_drawer_open { Color32::from_rgba_unmultiplied(255, 255, 255, 210) } else { text_dim() },
        );
        if lbtn_resp.on_hover_text("Switch map type and add or remove official weather layers").clicked() {
            self.weather_ui.layers_drawer_open = !self.weather_ui.layers_drawer_open;
        }

        // 3. Floating Interactive Layers Drawer (when open)
        if self.weather_ui.layers_drawer_open {
            let mut d_ui = ui.new_child(egui::UiBuilder::new().max_rect(drawer_rect));
            egui::Frame::new()
                .fill(hud_bg)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, hud_border))
                .inner_margin(egui::Margin::same(10))
                .show(&mut d_ui, |ui| {
                    ui.set_min_size(vec2(drawer_rect.width() - 20.0, drawer_rect.height() - 20.0));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Map Type & Layers").size(13.5).strong().color(hud_fg));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, "✕", "Close").clicked() {
                                self.weather_ui.layers_drawer_open = false;
                            }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("gmaps_layers_scroll").max_height(drawer_h - 68.0).show_following(ui, |ui| {
                        ui.label(RichText::new("MAP TYPE").size(11.0).strong().color(text_faint()));
                        ui.horizontal_wrapped(|ui| {
                            for bm in BasemapStyle::ALL {
                                if ui.selectable_label(self.weather_ui.basemap == bm, bm.label()).clicked() {
                                    self.weather_ui.basemap = bm;
                                    self.p.settings.weather_storm_mode = bm == BasemapStyle::StormMode;
                                    self.dirty = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("OFFICIAL WEATHER LAYERS (STACKABLE)").size(11.0).strong().color(text_faint()));
                        for l in RadarLayer::ALL {
                            let mut enabled = self.weather_ui.active_layers.contains(&l);
                            if ui.checkbox(&mut enabled, l.label()).changed() {
                                if enabled {
                                    if !self.weather_ui.active_layers.contains(&l) {
                                        self.weather_ui.active_layers.push(l);
                                    }
                                } else {
                                    self.weather_ui.active_layers.retain(|x| *x != l);
                                }
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("MAP OVERLAYS").size(11.0).strong().color(text_faint()));
                        ui.checkbox(&mut self.weather_ui.show_spc_overlay, "NOAA SPC Severe Outlooks");
                        ui.checkbox(&mut self.weather_ui.show_wind_particles, "Animated Wind Particles");
                        ui.checkbox(&mut self.weather_ui.show_map_labels, "City & State Labels");
                        ui.checkbox(&mut self.weather_ui.show_borders_grid, "Lat / Lon Grid");
                        ui.checkbox(&mut self.weather_ui.smooth_radar, "Smooth Radar Tiles");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Opacity").size(11.0).color(text_dim()));
                            ui.add(egui::Slider::new(&mut self.weather_ui.radar_opacity, 0.2..=1.0).show_value(false)).called("Layer opacity");
                            ui.label(RichText::new(format!("{:.0}%", self.weather_ui.radar_opacity * 100.0)).size(11.0).color(text_dim()));
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Reset Default").clicked() {
                                self.weather_ui.active_layers = vec![RadarLayer::NoaaNexradLoop];
                                self.weather_ui.show_spc_overlay = true;
                                self.weather_ui.show_wind_particles = true;
                                self.weather_ui.show_map_labels = true;
                                self.weather_ui.radar_opacity = 0.85;
                            }
                            if ui.button("Clear All Layers").clicked() {
                                self.weather_ui.active_layers.clear();
                                self.weather_ui.show_spc_overlay = false;
                                self.weather_ui.show_wind_particles = false;
                            }
                        });
                    });
                });
        }

        // 4. Bottom-Right Control Stack: Recenter (⌖) + Zoom (+ / Z / −)
        let mut z_ui = ui.new_child(egui::UiBuilder::new().max_rect(zoom_stack_rect));
        z_ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            // My Location / Recenter button
            let rec_btn = egui::Button::new(RichText::new("⌖").size(17.0).strong().color(hud_fg))
                .fill(hud_bg)
                .stroke(Stroke::new(1.0_f32, hud_border))
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(34.0, 34.0));
            if named(ui.add(rec_btn).on_hover_text("Recenter on your active location"), egui::WidgetType::Button, "Recenter on your active location").clicked() {
                self.weather_ui.map_lat = home_ll.0;
                self.weather_ui.map_lon = home_ll.1;
                if self.weather_ui.map_zoom < 6 {
                    self.weather_ui.map_zoom = 6;
                }
            }
            // Zoom Pill (+ / Z / −)
            egui::Frame::new()
                .fill(hud_bg)
                .corner_radius(CornerRadius::same(8))
                .stroke(Stroke::new(1.0_f32, hud_border))
                .inner_margin(egui::Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(34.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.vertical_centered(|ui| {
                        let plus = egui::Button::new(RichText::new("+").size(16.0).strong().color(hud_fg))
                            .frame(false)
                            .min_size(vec2(32.0, 32.0));
                        if named(ui.add(plus).on_hover_text("Zoom in (or scroll up / double-click)"), egui::WidgetType::Button, "Zoom in").clicked() {
                            self.weather_ui.map_zoom = (self.weather_ui.map_zoom + 1).min(12);
                        }
                        ui.separator();
                        ui.label(RichText::new(format!("Z{}", self.weather_ui.map_zoom)).size(11.0).strong().color(accent()));
                        ui.separator();
                        let minus = egui::Button::new(RichText::new("−").size(16.0).strong().color(hud_fg))
                            .frame(false)
                            .min_size(vec2(32.0, 32.0));
                        if named(ui.add(minus).on_hover_text("Zoom out (or scroll down)"), egui::WidgetType::Button, "Zoom out").clicked() {
                            self.weather_ui.map_zoom = self.weather_ui.map_zoom.saturating_sub(1).max(3);
                        }
                    });
                });
        });
    }

    fn wtab_radar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, wdata: Option<&weather::Weather>, pro: &weather_pro::ProWeatherData) {
        // Advance 11-frame official NOAA NEXRAD 50-minute loop cleanly
        if self.weather_ui.loop_playing && !reduce_motion() && self.weather_ui.last_frame_tick.elapsed().as_millis() >= 650 {
            self.weather_ui.last_frame_tick = Instant::now();
            self.weather_ui.frame_idx = (self.weather_ui.frame_idx + 1) % NEXRAD_LOOP_FRAMES.len();
        }
        if (self.weather_ui.show_wind_particles || self.weather_ui.loop_playing) && !reduce_motion() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        // Compact Top Ribbon (map pan/zoom/layers live directly on the map!)
        vpanel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.weather_ui.layout_mode, MapLayoutMode::Single, "Single Map");
                ui.selectable_value(&mut self.weather_ui.layout_mode, MapLayoutMode::Split, "Split (Expert)");
                ui.selectable_value(&mut self.weather_ui.layout_mode, MapLayoutMode::Quad, "Quad 2×2");
                ui.separator();
                if ui.button(if self.weather_ui.loop_playing { "⏸ Pause Loop" } else { "▶ Play Loop" }).clicked() {
                    self.weather_ui.loop_playing = !self.weather_ui.loop_playing;
                }
                let (_, frame_lbl) = NEXRAD_LOOP_FRAMES[self.weather_ui.frame_idx % NEXRAD_LOOP_FRAMES.len()];
                ui.label(RichText::new(format!("NEXRAD {frame_lbl}")).size(11.5).color(accent()));
                ui.separator();
                if ui.selectable_label(self.weather_ui.track_drawing, "Draw Storm Track (ETA)").clicked() {
                    self.weather_ui.track_drawing = !self.weather_ui.track_drawing;
                }
                if self.weather_ui.track_drawing {
                    ui.add(egui::DragValue::new(&mut self.weather_ui.storm_speed_kmh).range(10.0..=140.0).suffix(" km/h")).called("Storm speed");
                    if ui.button("Clear Track").clicked() {
                        self.weather_ui.track_start = None;
                        self.weather_ui.track_end = None;
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.weather_ui.custom_dbz_highlight, "Highlight dBZ");
                if self.weather_ui.custom_dbz_highlight {
                    ui.add(egui::DragValue::new(&mut self.weather_ui.dbz_min).range(10..=70).suffix(" dBZ")).called("Lowest dBZ");
                    ui.label("–");
                    ui.add(egui::DragValue::new(&mut self.weather_ui.dbz_max).range(20..=80).suffix(" dBZ")).called("Highest dBZ");
                }
            });
        });

        ui.add_space(6.0);
        let wind_spd = wdata.map(|w| w.current.wind).unwrap_or(20.0);
        let wind_dir = wdata.map(|w| w.current.wind_dir).unwrap_or(225.0);
        let home_ll = wdata
            .map(|w| (w.lat, w.lon))
            .unwrap_or((self.p.settings.weather_lat.max(1.0).min(80.0), if self.p.settings.weather_lon != 0.0 { self.p.settings.weather_lon } else { -98.5795 }));
        let avail = ui.available_size();
        let map_h = (avail.y - 6.0).max(380.0);
        let active_layers = self.weather_ui.active_layers.clone();

        match self.weather_ui.layout_mode {
            MapLayoutMode::Single => {
                let (r, _) = ui.allocate_exact_size(vec2(avail.x, map_h), Sense::hover());
                self.render_radar_pane(ui, ctx, r, &active_layers, 0, pro, home_ll, wind_spd, wind_dir, true);
            }
            MapLayoutMode::Split => {
                let hw = (avail.x - 8.0) * 0.5;
                let sec = [self.weather_ui.secondary_layer];
                ui.horizontal(|ui| {
                    let (r1, _) = ui.allocate_exact_size(vec2(hw, map_h), Sense::hover());
                    self.render_radar_pane(ui, ctx, r1, &active_layers, 1, pro, home_ll, wind_spd, wind_dir, true);
                    let (r2, _) = ui.allocate_exact_size(vec2(hw, map_h), Sense::hover());
                    self.render_radar_pane(ui, ctx, r2, &sec, 2, pro, home_ll, wind_spd, wind_dir, false);
                });
            }
            MapLayoutMode::Quad => {
                let hw = (avail.x - 8.0) * 0.5;
                let hh = (map_h - 8.0) * 0.5;
                ui.horizontal(|ui| {
                    let (r1, _) = ui.allocate_exact_size(vec2(hw, hh), Sense::hover());
                    self.render_radar_pane(ui, ctx, r1, &[RadarLayer::NoaaNexradLoop], 1, pro, home_ll, wind_spd, wind_dir, false);
                    let (r2, _) = ui.allocate_exact_size(vec2(hw, hh), Sense::hover());
                    self.render_radar_pane(ui, ctx, r2, &[RadarLayer::NoaaOpenGeoEchoTops], 2, pro, home_ll, wind_spd, wind_dir, false);
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (r3, _) = ui.allocate_exact_size(vec2(hw, hh), Sense::hover());
                    self.render_radar_pane(ui, ctx, r3, &[RadarLayer::NoaaGoesEastIr], 3, pro, home_ll, wind_spd, wind_dir, false);
                    let (r4, _) = ui.allocate_exact_size(vec2(hw, hh), Sense::hover());
                    self.render_radar_pane(ui, ctx, r4, &[RadarLayer::NoaaMrmsPrecip24h], 4, pro, home_ll, wind_spd, wind_dir, false);
                });
            }
        }
    }

    // ------------------------------------------------------------ Tab 3: Alerts, SPC Outlooks, NHC & AFD

    fn wtab_alerts(&mut self, ui: &mut egui::Ui, pro: &weather_pro::ProWeatherData) {
        egui::ScrollArea::vertical().id_salt("w_alerts_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            // Live NOAA SPC Outlooks (GeoJSON) + NHC Active Hurricanes
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width(w * 0.52 - 24.0);
                    section_title(ui, "NOAA Storm Prediction Center (SPC) Live Outlooks");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Day 1:").strong().size(12.0));
                        if pro.spc_day1.is_empty() {
                            nothing_active(ui, pro, "spc.noaa.gov", "No severe convective risk areas active.");
                        } else {
                            for a in &pro.spc_day1 {
                                badge(ui, &a.label, Color32::from_rgb(a.color[0], a.color[1], a.color[2]));
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Day 2:").strong().size(12.0));
                        if pro.spc_day2.is_empty() {
                            nothing_active(ui, pro, "spc.noaa.gov", "No Day 2 severe risk areas active.");
                        } else {
                            for a in &pro.spc_day2 {
                                badge(ui, &a.label, Color32::from_rgb(a.color[0], a.color[1], a.color[2]));
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, url) in [
                            ("SPC Day 1 Outlook ↗", "https://www.spc.noaa.gov/products/outlook/day1otlk.html"),
                            ("SPC Mesoscale Discussions ↗", "https://www.spc.noaa.gov/products/md/"),
                            ("SPC Storm Reports ↗", "https://www.spc.noaa.gov/climo/reports/today.html"),
                            ("WPC Excessive Rainfall ↗", "https://www.wpc.ncep.noaa.gov/qpf/excessive_rainfall_outlook_ero.php"),
                            ("CPC Climate Outlooks ↗", "https://www.cpc.ncep.noaa.gov/"),
                        ] {
                            if ui.button(lbl).clicked() {
                                fsutil::open_url(url);
                            }
                        }
                    });
                });
                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "NOAA National Hurricane Center (NHC)");
                    if pro.hurricanes.is_empty() {
                        nothing_active(ui, pro, "nhc.noaa.gov", "No active NHC tropical cyclones at this time.");
                    } else {
                        for h in &pro.hurricanes {
                            ui.horizontal_wrapped(|ui| {
                                badge(ui, &h.classification, bad());
                                ui.label(RichText::new(&h.name).strong());
                                ui.label(RichText::new(format!("{} · {} · {}", h.wind_kt, h.pressure_mb, h.movement)).size(11.5).color(text_dim()));
                                if text_link(ui, "NHC Advisory ↗").clicked() {
                                    fsutil::open_url(&h.advisory_url);
                                }
                            });
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("NHC Tropical Outlook ↗").clicked() {
                            fsutil::open_url("https://www.nhc.noaa.gov/");
                        }
                        if ui.button("NOAA Hurricane Hunter Recon ↗").clicked() {
                            fsutil::open_url("https://www.nhc.noaa.gov/recon.php");
                        }
                        if ui.button("NOAA Tsunami.gov ↗").clicked() {
                            fsutil::open_url("https://www.tsunami.gov/");
                        }
                    });
                });
            });

            // Official NOAA / NWS Area Forecast Discussion (AFD)
            if let Some(afd) = &pro.afd {
                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    ui.horizontal(|ui| {
                        section_title(ui, &format!("Area Forecast Discussion · {}", afd.office));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(if self.weather_ui.show_full_afd { "Collapse" } else { "Expand Full AFD" }).clicked() {
                                self.weather_ui.show_full_afd = !self.weather_ui.show_full_afd;
                            }
                        });
                    });
                    let max_h = if self.weather_ui.show_full_afd { 320.0 } else { 110.0 };
                    egui::ScrollArea::vertical().id_salt("afd_text_scroll").auto_shrink([false, true]).max_height(max_h).show_following(ui, |ui| {
                        ui.label(RichText::new(&afd.text).monospace().size(11.0).color(text_dim()));
                    });
                });
            }

            ui.add_space(10.0);
            // Active Local & National NOAA/NWS Warnings
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    section_title(ui, &format!("Active NOAA / NWS Warnings ({} Local · {} National Severe)", pro.local_alerts.len(), pro.national_alerts.len()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(field(&mut self.weather_ui.alert_filter, "Filter tornado, flood, state…").desired_width(210.0));
                    });
                });
                let q = self.weather_ui.alert_filter.to_lowercase();
                let all_alerts = pro.local_alerts.iter().chain(pro.national_alerts.iter());
                let mut shown = 0usize;
                for a in all_alerts {
                    if !q.is_empty() && !a.event.to_lowercase().contains(&q) && !a.area.to_lowercase().contains(&q) {
                        continue;
                    }
                    shown += 1;
                    let col = if a.severity == "Extreme" || a.event.contains("Tornado") { bad() } else if a.severity == "Severe" { warn() } else { accent() };
                    ui.horizontal(|ui| {
                        badge(ui, &a.severity.to_uppercase(), col);
                        ui.label(RichText::new(&a.event).strong().color(col));
                        ui.label(RichText::new(trim(&a.area, 64)).size(11.5).color(text_dim()));
                    });
                    if !a.headline.is_empty() {
                        ui.label(RichText::new(&a.headline).size(12.0));
                    }
                    if !a.instruction.is_empty() {
                        ui.label(RichText::new(trim(&a.instruction, 180)).size(11.0).color(text_faint()));
                    }
                    ui.separator();
                    if shown >= 20 {
                        break;
                    }
                }
                if shown == 0 {
                    nothing_active(ui, pro, "api.weather.gov", if q.is_empty() { "No active severe alerts." } else { "No active severe alerts match your filter." });
                }
            });
        });
    }

    // ------------------------------------------------------------ Tab 4: Atmospheric Soundings & 5-Agency Models

    fn wtab_models(&mut self, ui: &mut egui::Ui, pro: &weather_pro::ProWeatherData, lat: f64, lon: f64, use_f: bool) {
        egui::ScrollArea::vertical().id_salt("w_models_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            // Vertical Atmospheric Sounding (NOAA GFS 1000 -> 200 hPa)
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Atmospheric Sounding · NOAA GFS Vertical Profile (1000 → 200 hPa)");
                if let Some(snd) = &pro.sounding {
                    ui.horizontal_wrapped(|ui| {
                        badge(ui, &snd.storm_mode_hint, if snd.cape_jkg >= 1000.0 { warn() } else { accent() });
                        ui.label(format!("CAPE: {:.0} J/kg", snd.cape_jkg));
                        ui.label(format!("· 0–6 km Shear: {:.0} kt", snd.bulk_shear_0_6km_kt));
                        ui.label(format!("· Mid Lapse: {:.1} °C/km", snd.lapse_rate_mid));
                        ui.label(format!("· Freezing Lvl: {:.0} m", snd.freezing_level_m));
                        ui.label(format!("· LCL: {:.0} m", snd.lcl_m));
                    });
                    ui.add_space(6.0);
                    let (sr, _) = ui.allocate_exact_size(vec2(w - 56.0, 210.0), Sense::hover());
                    dot_matrix_well(ui.painter(), sr);
                    let inner = sr.shrink2(vec2(52.0, 14.0));
                    let p = ui.painter();
                    let map_pt = |tc: f64, hpa: u32| {
                        let tx = ((tc + 65.0) / 105.0).clamp(0.0, 1.0) as f32;
                        let ty = ((1000.0 - hpa as f64) / 800.0).clamp(0.0, 1.0) as f32;
                        pos2(inner.left() + tx * inner.width(), inner.bottom() - ty * inner.height())
                    };
                    let z0 = map_pt(0.0, 1000).x;
                    p.line_segment([pos2(z0, inner.top()), pos2(z0, inner.bottom())], Stroke::new(1.0_f32, with_alpha(accent(), 140)));
                    p.text(pos2(z0 + 3.0, inner.top() + 6.0), Align2::LEFT_CENTER, "0°C", FontId::proportional(10.0), accent());

                    let mut t_pts = Vec::new();
                    let mut d_pts = Vec::new();
                    for lv in &snd.levels {
                        let tp = map_pt(lv.temp_c, lv.pressure_hpa);
                        let dp = map_pt(lv.dew_c, lv.pressure_hpa);
                        t_pts.push(tp);
                        d_pts.push(dp);
                        p.text(pos2(sr.left() + 6.0, tp.y), Align2::LEFT_CENTER, format!("{} hPa", lv.pressure_hpa), FontId::proportional(9.5), text_faint());
                        p.text(pos2(sr.right() - 6.0, tp.y), Align2::RIGHT_CENTER, format!("{:.0} km/h {}", lv.wind_kmh, compass(lv.wind_dir)), FontId::proportional(9.5), text_dim());
                    }
                    if t_pts.len() >= 2 {
                        p.add(Shape::line(t_pts, Stroke::new(2.4_f32, Color32::from_rgb(240, 86, 72))));
                        p.add(Shape::line(d_pts, Stroke::new(2.2_f32, Color32::from_rgb(18, 194, 185))));
                    }
                } else {
                    waiting(ui, pro, "the sounding");
                }
            });

            ui.add_space(10.0);
            // 5-Agency Multi-Model Forecast Comparison
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    section_title(ui, "Five Agency Models Compared");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.selectable_value(&mut self.weather_ui.model_metric, 2, "Wind");
                        ui.selectable_value(&mut self.weather_ui.model_metric, 1, "Precip");
                        ui.selectable_value(&mut self.weather_ui.model_metric, 0, "Temperature");
                    });
                });
                if pro.models.is_empty() {
                    waiting(ui, pro, "the model forecasts");
                } else {
                    ui.label(RichText::new("NOAA GFS, NOAA HRRR, ECMWF, DWD ICON and ECCC GEM").size(12.0).color(text_dim()));
                    let (mr, _) = ui.allocate_exact_size(vec2(w - 56.0, 140.0), Sense::hover());
                    dot_matrix_well(ui.painter(), mr);
                    let inner = mr.shrink(6.0);
                    let mut all_max = 10.0_f32;
                    let series: Vec<(Vec<f32>, Color32, String)> = pro
                        .models
                        .iter()
                        .map(|m| {
                            let v: Vec<f32> = match self.weather_ui.model_metric {
                                1 => m.precip.clone(),
                                2 => m.wind.clone(),
                                _ => m.temps.iter().map(|t| if use_f { *t * 9.0 / 5.0 + 32.0 } else { *t }).collect(),
                            };
                            for x in &v {
                                all_max = all_max.max(*x + 4.0);
                            }
                            (v, Color32::from_rgb(m.color[0], m.color[1], m.color[2]), format!("{} ({})", m.name, m.agency))
                        })
                        .collect();
                    for (vals, col, _) in &series {
                        if vals.len() >= 2 {
                            neatcraft_spline(ui.painter(), inner, vals, all_max, *col, false, true);
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (_, col, name) in &series {
                            badge(ui, name, *col);
                        }
                    });
                }
            });

            ui.add_space(10.0);
            // Historical Archive Explorer (ERA5 / NOAA NCEI / NOAA NESDIS)
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Official Historical Weather & Radar Archive (ERA5 · NOAA NCEI · NESDIS)");
                ui.horizontal_wrapped(|ui| {
                    ui.label("From:");
                    ui.add(field(&mut self.weather_ui.archive_start, "YYYY-MM-DD").named("From date").desired_width(96.0));
                    ui.label("To:");
                    ui.add(field(&mut self.weather_ui.archive_end, "YYYY-MM-DD").named("To date").desired_width(96.0));
                    if action_button(ui, "Load Archive", true).clicked() {
                        weather_pro::spawn_archive_fetch(
                            self.weather_ui.pro.clone(),
                            lat,
                            lon,
                            self.weather_ui.archive_start.clone(),
                            self.weather_ui.archive_end.clone(),
                        );
                    }
                    if ui.button("NOAA NCEI NEXRAD (1991+) ↗").clicked() {
                        fsutil::open_url("https://www.ncei.noaa.gov/products/radar/next-generation-weather-radar");
                    }
                    if ui.button("NOAA NESDIS GOES Archive ↗").clicked() {
                        fsutil::open_url("https://www.star.nesdis.noaa.gov/goes/");
                    }
                });
                for d in pro.archive_days.iter().take(12) {
                    ui.horizontal(|ui| {
                        left_label(ui, 92.0, RichText::new(chrono::NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").map(|x| x.format("%a %b %-d").to_string()).unwrap_or_else(|_| d.date.clone())).strong());
                        left_label(ui, 120.0, format!("{} / {}", fmt_temp(d.max_c, use_f), fmt_temp(d.min_c, use_f)));
                        left_label(ui, 100.0, format!("Precip {:.1} mm", d.precip_mm));
                        left_label(ui, 100.0, format!("Snow {:.1} cm", d.snowfall_cm));
                        ui.label(RichText::new(format!("Max wind {:.0} km/h", d.max_wind_kmh)).color(text_dim()));
                    });
                }
            });
        });
    }

    // ------------------------------------------------------------ Tab 5: Aviation (AWC), Space Weather (SWPC), Air Quality & Winter

    fn wtab_ground(&mut self, ui: &mut egui::Ui, pro: &weather_pro::ProWeatherData, use_f: bool) {
        egui::ScrollArea::vertical().id_salt("w_ground_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            // Row 1: NOAA Aviation Weather Center (Global METAR + TAF) & NOAA Space Weather Prediction Center (SWPC)
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width(w * 0.52 - 24.0);
                    section_title(ui, "NOAA Aviation Weather Center · Global METAR & TAF");
                    if let Some(awc) = &pro.awc {
                        let fcol = match awc.flight_cat.as_str() {
                            "VFR" => good(),
                            "MVFR" => accent(),
                            "IFR" => bad(),
                            "LIFR" => Color32::from_rgb(196, 72, 224),
                            _ => text_dim(),
                        };
                        ui.horizontal(|ui| {
                            badge(ui, &awc.flight_cat, fcol);
                            ui.label(RichText::new(format!("{} · {}", awc.icao, awc.name)).strong());
                        });
                        let mut parts = Vec::new();
                        if let Some(tc) = awc.temp_c {
                            parts.push(format!("Temp {}", fmt_temp(tc, use_f)));
                        }
                        if let Some(dp) = awc.dewp_c {
                            parts.push(format!("Dew {}", fmt_temp(dp, use_f)));
                        }
                        if let Some(wk) = awc.wind_kt {
                            let wd = awc.wind_dir.map(|d| format!("{d:.0}°")).unwrap_or_else(|| "VRB".into());
                            let g = awc.gust_kt.map(|g| format!("G{g:.0}")).unwrap_or_default();
                            parts.push(format!("Wind {wd} @ {wk:.0}{g} kt"));
                        }
                        if let Some(al) = awc.altim_hpa {
                            parts.push(format!("Altim {al:.1} hPa"));
                        }
                        if !awc.visib.is_empty() {
                            parts.push(format!("Vis {}", awc.visib));
                        }
                        ui.label(RichText::new(parts.join(" · ")).size(11.5).color(text_dim()));
                        if !awc.raw_metar.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(&awc.raw_metar).monospace().size(11.0).color(accent()));
                        }
                        if !awc.raw_taf.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new("Official Airport TAF:").size(11.0).strong());
                            ui.label(RichText::new(&awc.raw_taf).monospace().size(11.0).color(text_dim()));
                        }
                    } else if let Some(st) = &pro.station {
                        ui.label(RichText::new(format!("{} ({})", st.station_name, st.station_id)).strong());
                        if !st.raw_metar.is_empty() {
                            ui.label(RichText::new(&st.raw_metar).monospace().size(11.0).color(accent()));
                        }
                    } else {
                        waiting(ui, pro, "the nearest airport report");
                    }
                });

                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "NOAA Space Weather Prediction Center (SWPC)");
                    if let Some(sp) = &pro.space {
                        ui.horizontal_wrapped(|ui| {
                            let sc_col = |s: &str| if s == "0" { good() } else if s == "1" || s == "2" { warn() } else { bad() };
                            badge(ui, &format!("R{} Radio ({})", sp.r_scale, sp.r_text), sc_col(&sp.r_scale));
                            badge(ui, &format!("S{} Solar ({})", sp.s_scale, sp.s_text), sc_col(&sp.s_scale));
                            badge(ui, &format!("G{} Geomag ({})", sp.g_scale, sp.g_text), sc_col(&sp.g_scale));
                        });
                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("Planetary Kp Index: {:.2}  (Updated {} UTC)", sp.kp_latest, sp.updated)).strong());
                        ui.label(RichText::new(&sp.aurora_note).size(11.5).color(text_dim()));
                        if sp.kp_history.len() >= 2 {
                            ui.add_space(4.0);
                            let (kr, _) = ui.allocate_exact_size(vec2((w * 0.48 - 64.0).max(220.0), 68.0), Sense::hover());
                            dot_matrix_well(ui.painter(), kr);
                            let kcol = if sp.kp_latest >= 5.0 { bad() } else if sp.kp_latest >= 3.5 { warn() } else { good() };
                            neatcraft_spline(ui.painter(), kr.shrink(4.0), &sp.kp_history, 9.0, kcol, true, true);
                        }
                    } else {
                        waiting(ui, pro, "space weather");
                    }
                });
            });

            ui.add_space(10.0);
            // Row 2: Air Quality (EPA / Copernicus CAMS) & Official Ground Portals
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width(w * 0.52 - 24.0);
                    section_title(ui, "Air Quality & Wildfire Smoke (US EPA · EU Copernicus CAMS)");
                    if let Some(aq) = &pro.aqi {
                        let (cat, rgb_c) = aq.category();
                        ui.horizontal(|ui| {
                            badge(ui, cat, Color32::from_rgb(rgb_c[0], rgb_c[1], rgb_c[2]));
                            ui.label(RichText::new(format!("US AQI {:.0} · EU AQI {:.0}", aq.us_aqi, aq.eu_aqi)).size(16.0).strong());
                        });
                        ui.label(format!("PM2.5: {:.1} µg/m³ · PM10: {:.1} µg/m³ · Dust: {:.1} µg/m³", aq.pm25, aq.pm10, aq.dust));
                        ui.label(format!("Ozone (O₃): {:.1} · NO₂: {:.1} · SO₂: {:.1} · CO: {:.0} µg/m³", aq.ozone, aq.no2, aq.so2, aq.co));
                        if aq.hourly_aqi.len() >= 2 {
                            let (ar, _) = ui.allocate_exact_size(vec2((w * 0.52 - 56.0).max(240.0), 72.0), Sense::hover());
                            dot_matrix_well(ui.painter(), ar);
                            neatcraft_spline(ui.painter(), ar.shrink(4.0), &aq.hourly_aqi, 200.0, Color32::from_rgb(rgb_c[0], rgb_c[1], rgb_c[2]), true, true);
                        }
                    } else {
                        waiting(ui, pro, "air quality");
                    }
                });

                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "Official Agency Maps & Ground Feeds");
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, url) in [
                            ("EPA AirNow Smoke & Fire Map ↗", "https://fire.airnow.gov/"),
                            ("NOAA NDBC Marine Buoys ↗", "https://www.ndbc.noaa.gov/"),
                            ("NOAA Water Prediction (NWPS) ↗", "https://water.noaa.gov/"),
                            ("NOAA Aviation Weather Center ↗", "https://aviationweather.gov/"),
                            ("NOAA Space Weather Dashboard ↗", "https://www.swpc.noaa.gov/"),
                            ("NASA Worldview Satellite ↗", "https://worldview.earthdata.nasa.gov/"),
                        ] {
                            if ui.button(lbl).clicked() {
                                fsutil::open_url(url);
                            }
                        }
                    });
                });
            });

            ui.add_space(10.0);
            // Winter Precipitation Type & Snowfall
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Winter Precipitation Type, Snowfall & Freezing Level · NOAA GFS (Next 24h)");
                if pro.winter.is_empty() {
                    waiting(ui, pro, "the hourly snow and rain forecast");
                } else {
                    for h in pro.winter.iter().take(12) {
                        let t_lbl = h.time.split('T').nth(1).unwrap_or(&h.time);
                        let pcol = match h.ptype.as_str() {
                            "Snow" => accent(),
                            "Freezing Rain" | "Wintry Mix / Sleet" => bad(),
                            "Rain" => Color32::from_rgb(18, 194, 185),
                            _ => text_faint(),
                        };
                        ui.horizontal(|ui| {
                            left_label(ui, 56.0, RichText::new(t_lbl).strong());
                            badge(ui, &h.ptype, pcol);
                            left_label(ui, 72.0, fmt_temp(h.temp_c, use_f));
                            left_label(ui, 100.0, format!("Rain {:.1} mm", h.rain_mm));
                            left_label(ui, 110.0, format!("Snow {:.1} cm", h.snowfall_cm));
                            ui.label(RichText::new(format!("Depth {:.2} m · Frz Lvl {:.0} m", h.snow_depth_m, h.freezing_m)).size(11.5).color(text_dim()));
                        });
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------ Tab 6: Official Sources Directory & Health

    fn wtab_sources(&mut self, ui: &mut egui::Ui, wdata: Option<&weather::Weather>, pro: &weather_pro::ProWeatherData) {
        egui::ScrollArea::vertical().id_salt("w_sources_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Official Meteorological Agencies Powering Weather Studio");
                ui.label(
                    RichText::new(
                        "NeatCraft connects directly to official government and national meteorological agencies — NOAA / National Weather Service, NOAA openGeo, SPC, NHC, Aviation Weather Center, Space Weather Prediction Center, MET Norway, Environment & Climate Change Canada, NASA Earthdata GIBS, ECMWF, and DWD — with no commercial third-party weather aggregators.",
                    )
                    .size(12.0)
                    .color(text_dim()),
                );
                if let Some(wd) = wdata {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        badge(ui, "PRIMARY FORECAST", good());
                        ui.label(RichText::new(&wd.source).strong());
                    });
                }
            });

            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Live Official Agency Feed Status");
                if pro.sources.is_empty() {
                    ui.label(RichText::new("Choose Refresh Official to check which agency feeds answer.").color(text_dim()));
                } else {
                    for s in &pro.sources {
                        ui.horizontal(|ui| {
                            let (word, col) = if s.on_demand { ("ON DEMAND", text_dim()) } else if s.online { ("ONLINE", good()) } else { ("NO ANSWER", warn()) };
                            badge(ui, word, col);
                            left_label(ui, 280.0, RichText::new(&s.agency).strong());
                            ui.label(RichText::new(&s.host).monospace().size(11.0).color(accent()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Open Portal ↗").clicked() {
                                    fsutil::open_url(&s.portal_url);
                                }
                            });
                        });
                        ui.label(RichText::new(format!("{} — {}", s.feed, s.detail)).size(11.5).color(text_dim()));
                        ui.separator();
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------ Tab 7: Saved Locations (Up to 2,000)

    fn wtab_locations(&mut self, ui: &mut egui::Ui) {
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, "Find & Add Location (Supports up to 2,000 Saved Locations)");
            let (results, searching) = self.weather.lock().map(|w| (w.search.clone(), w.searching)).unwrap_or_default();
            ui.horizontal(|ui| {
                let r = ui.add(field(&mut self.weather_ui.loc_search, "Search any city worldwide…").desired_width(280.0));
                if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || action_button(ui, "Search", true).clicked() {
                    if self.weather_ui.loc_search.trim().len() >= 2 {
                        weather::start_search(&self.weather, self.weather_ui.loc_search.trim().to_string());
                    }
                }
                if searching {
                    ui.spinner();
                }
            });
            if !results.is_empty() && !self.weather_ui.loc_search.is_empty() {
                ui.add_space(6.0);
                for pl in results.iter().take(6) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&pl.name).strong());
                        ui.label(RichText::new(format!("({:.2}, {:.2})", pl.lat, pl.lon)).size(11.5).color(text_faint()));
                        if ui.button("Switch & Save").clicked() {
                            self.p.settings.weather_place = pl.name.clone();
                            self.p.settings.weather_lat = pl.lat;
                            self.p.settings.weather_lon = pl.lon;
                            if self.p.settings.saved_locations.len() < 2000 && !self.p.settings.saved_locations.iter().any(|l| l.name == pl.name) {
                                self.p.settings.saved_locations.push(SavedLocation { name: pl.name.clone(), lat: pl.lat, lon: pl.lon, pinned: false });
                            }
                            self.weather_ui.map_lat = pl.lat;
                            self.weather_ui.map_lon = pl.lon;
                            self.weather_ui.map_centered = true;
                            self.dirty = true;
                            weather::refresh(&self.weather, pl.lat, pl.lon, pl.name.clone());
                            weather_pro::spawn_pro_refresh(self.weather_ui.pro.clone(), pl.lat, pl.lon);
                            self.weather_ui.loc_search.clear();
                            self.weather_ui.tab = WeatherTab::Home;
                        }
                    });
                }
            }
        });
        ui.add_space(10.0);
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, &format!("Saved Locations ({} / 2,000)", self.p.settings.saved_locations.len()));
            let locs = self.p.settings.saved_locations.clone();
            if locs.is_empty() {
                ui.label(RichText::new("No saved locations yet. Search above or click '★ Save Place' on your current location.").color(text_faint()));
            }
            let mut del_idx: Option<usize> = None;
            egui::ScrollArea::vertical().id_salt("saved_locs_scroll").max_height(320.0).show_following(ui, |ui| {
                for (i, loc) in locs.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&loc.name).strong());
                        ui.label(RichText::new(format!("{:.2}, {:.2}", loc.lat, loc.lon)).size(11.5).color(text_faint()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, "✕", "Close").clicked() {
                                del_idx = Some(i);
                            }
                            if ui.button("Open").clicked() {
                                self.p.settings.weather_place = loc.name.clone();
                                self.p.settings.weather_lat = loc.lat;
                                self.p.settings.weather_lon = loc.lon;
                                self.weather_ui.map_lat = loc.lat;
                                self.weather_ui.map_lon = loc.lon;
                                self.weather_ui.map_centered = true;
                                self.dirty = true;
                                weather::refresh(&self.weather, loc.lat, loc.lon, loc.name.clone());
                                weather_pro::spawn_pro_refresh(self.weather_ui.pro.clone(), loc.lat, loc.lon);
                                self.weather_ui.tab = WeatherTab::Home;
                            }
                        });
                    });
                }
            });
            if let Some(i) = del_idx {
                self.p.settings.saved_locations.remove(i);
                self.dirty = true;
            }
        });
    }
}
