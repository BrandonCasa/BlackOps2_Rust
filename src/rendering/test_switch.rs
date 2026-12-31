//! Toggle one rendering contribution while inspecting a frozen gameplay pose.
//! Normal builds always render all contributions and have no mutable switches.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "dev-tools", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "dev-tools", serde(rename_all = "snake_case"))]
pub(crate) enum RenderFeature {
    ContactShadows,
    TemporalLighting,
    EmissiveLights,
    MuzzleEffects,
    FilmBloom,
    BspSun,
    #[cfg(feature = "dev-tools")]
    BallisticBlade,
}

#[cfg(not(feature = "dev-tools"))]
impl RenderFeature {
    pub(crate) const fn enabled(self) -> bool {
        true
    }
}

#[cfg(feature = "dev-tools")]
impl RenderFeature {
    fn flag(self) -> &'static std::sync::atomic::AtomicBool {
        use std::sync::{OnceLock, atomic::AtomicBool};
        static CONTACT: OnceLock<AtomicBool> = OnceLock::new();
        static TEMPORAL: OnceLock<AtomicBool> = OnceLock::new();
        static EMISSIVE: OnceLock<AtomicBool> = OnceLock::new();
        static MUZZLE: OnceLock<AtomicBool> = OnceLock::new();
        static BLOOM: AtomicBool = AtomicBool::new(true);
        static SUN: OnceLock<AtomicBool> = OnceLock::new();
        static BLADE: AtomicBool = AtomicBool::new(true);
        let (flag, name) = match self {
            Self::ContactShadows => (&CONTACT, "ORIGINS_CONTACT_SHADOWS"),
            Self::TemporalLighting => (&TEMPORAL, "ORIGINS_TEMPORAL_LIGHTING"),
            Self::EmissiveLights => (&EMISSIVE, "ORIGINS_EMISSIVE_LIGHTS"),
            Self::MuzzleEffects => (&MUZZLE, "ORIGINS_MUZZLE_EFFECTS"),
            Self::FilmBloom => return &BLOOM,
            Self::BspSun => (&SUN, "ORIGINS_BSP_SUN"),
            Self::BallisticBlade => return &BLADE,
        };
        flag.get_or_init(|| AtomicBool::new(std::env::var(name).as_deref() != Ok("0")))
    }

    pub(crate) fn enabled(self) -> bool {
        self.flag().load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn set(self, enabled: bool) {
        self.flag()
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
    }
}
