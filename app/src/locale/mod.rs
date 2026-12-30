pub mod collation;
pub mod icu;
pub mod relative_time;

pub fn tr(key: &str) -> String {
    zenith_player_lib::i18n::current().get(key).to_string()
}
