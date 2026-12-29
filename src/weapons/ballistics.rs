use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HitRegion {
    None,
    Helmet,
    Head,
    Neck,
    UpperTorso,
    MidTorso,
    LowerTorso,
    RightUpperArm,
    LeftUpperArm,
    RightLowerArm,
    LeftLowerArm,
    RightHand,
    LeftHand,
    RightUpperLeg,
    LeftUpperLeg,
    RightLowerLeg,
    LeftLowerLeg,
    RightFoot,
    LeftFoot,
    Gun,
    Shield,
    Torso,
    Arm,
    LeftArm,
    RightArm,
    Powerplant,
    Leg,
}
impl HitRegion {
    pub fn native_index(self) -> usize {
        match self {
            Self::None => 0,
            Self::Helmet => 1,
            Self::Head => 2,
            Self::Neck => 3,
            Self::UpperTorso => 4,
            Self::MidTorso | Self::Torso | Self::Powerplant => 5,
            Self::LowerTorso => 6,
            Self::RightUpperArm | Self::RightArm | Self::Arm => 7,
            Self::LeftUpperArm | Self::LeftArm => 8,
            Self::RightLowerArm => 9,
            Self::LeftLowerArm => 10,
            Self::RightHand => 11,
            Self::LeftHand => 12,
            Self::RightUpperLeg | Self::Leg => 13,
            Self::LeftUpperLeg => 14,
            Self::RightLowerLeg => 15,
            Self::LeftLowerLeg => 16,
            Self::RightFoot => 17,
            Self::LeftFoot => 18,
            Self::Gun => 19,
            Self::Shield => 20,
        }
    }
    pub fn head(self) -> bool {
        matches!(self, Self::Head | Self::Helmet)
    }
    pub fn left_arm(self) -> bool {
        matches!(
            self,
            Self::LeftArm | Self::LeftUpperArm | Self::LeftLowerArm | Self::LeftHand
        )
    }
    pub fn right_arm(self) -> bool {
        matches!(
            self,
            Self::Arm
                | Self::RightArm
                | Self::RightUpperArm
                | Self::RightLowerArm
                | Self::RightHand
        )
    }
    pub fn leg(self) -> bool {
        matches!(
            self,
            Self::Leg
                | Self::RightUpperLeg
                | Self::LeftUpperLeg
                | Self::RightLowerLeg
                | Self::LeftLowerLeg
                | Self::RightFoot
                | Self::LeftFoot
        )
    }
}
pub fn damage_at(definition: &WeaponDefinition, distance: f32, region: HitRegion) -> u32 {
    if definition.mechanics.delivery == crate::origins::content::WeaponDelivery::Melee {
        return definition.damage;
    }
    let [near, far] = definition.mechanics.damage_range;
    let fraction = if far > near {
        ((distance - near) / (far - near)).clamp(0., 1.)
    } else {
        0.
    };
    let damage = definition.damage as f32
        + (definition.mechanics.minimum_damage as f32 - definition.damage as f32) * fraction;
    location_damage(definition, damage as u32, region)
}
pub fn location_damage(definition: &WeaponDefinition, damage: u32, region: HitRegion) -> u32 {
    if definition.mechanics.delivery == crate::origins::content::WeaponDelivery::Melee {
        return damage;
    }
    (damage as f64 * definition.mechanics.hit_multipliers[region.native_index()] as f64)
        .trunc()
        .max(1.) as u32
}

pub fn sample(seed: u64) -> f32 {
    let mut value = seed.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 40) as f32 / (1_u32 << 24) as f32
}
pub fn spread_direction(rotation: Quat, degrees: f32, seed: u64) -> Dir3 {
    let radius = sample(seed) * degrees.to_radians().tan();
    let angle = sample(seed.wrapping_add(1)) * std::f32::consts::TAU;
    Dir3::new(rotation * Vec3::new(radius * angle.cos(), radius * angle.sin(), -1.))
        .unwrap_or(Dir3::NEG_Z)
}
