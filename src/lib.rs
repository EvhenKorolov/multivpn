//! Ядро MultiVPN: поиск профилей и управление несколькими процессами OpenVPN.
//! От интерфейса не зависит, поэтому его можно запускать и из консоли (см. examples).
pub mod geo;
pub mod health;
pub mod net;
pub mod network;
pub mod profiles;
pub mod secrets;
pub mod service;
pub mod session;
pub mod settings;
pub mod shortcuts;
pub mod stats;
pub mod system;
pub mod transfer;
