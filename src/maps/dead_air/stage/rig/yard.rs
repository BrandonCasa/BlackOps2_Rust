//! Common fittings from the shipyard. A face points out of the structure,
//! and the cross product with deck-up gives the observer's right.
use super::*;

pub(in crate::maps::dead_air) const GASKET:u32 = 0x15191b | Model::CERAMIC;
pub(in crate::maps::dead_air) const WARM:u32 = 0xffd393 | GLOW;
pub(in crate::maps::dead_air) const GALVANIZED:u32=0x84918e|Model::METAL;
pub(in crate::maps::dead_air) const DANGER:u32=0x923e2e;
pub(in crate::maps::dead_air) const BRONZE:u32=0x977653|Model::METAL;

pub(in crate::maps::dead_air) fn size(n:Vec3,width:f32,height:f32,depth:f32)->Vec3 {
    Vec3::Y.cross(n).abs()*width+Vec3::Y*height+n.abs()*depth
}

// In runs of a few hundred fasteners, use the head alone. Give the larger
// captive nuts within arm's reach a separate boss, bolt and washer.
pub(in crate::maps::dead_air) fn rivet(m:&mut Model,p:Vec3,n:Vec3,r:f32,paint:u32) {
    m.add(Cylinder::new(r,r*0.78).mesh().resolution(6).build(),p+n*r*0.3,
        Quat::from_rotation_arc(Vec3::Y,n),paint);
}

pub(in crate::maps::dead_air) fn tag(m:&mut Model,p:Vec3,n:Vec3,w:f32,h:f32,paint:u32) {
    let a=Vec3::Y.cross(n);
    m.bevel(p-n*0.016,size(n,w,h,0.032),0.009,paint);
    for s in [-1.,1.] {
        for t in [-1.,1.] {
            rivet(m,p+a*s*(w*0.5-0.027)+Vec3::Y*t*(h*0.5-0.027),n,0.009,STEEL);
        }
    }
}

/// Steel impact cage, spun shade, dark gasket and a small opal lens. Tuck
/// the luminous surface behind the rim instead of lighting the whole cap.
pub(in crate::maps::dead_air) fn pendant(m:&mut Model,top:Vec3,paint:u32,lens:u32) {
    let down=Vec3::NEG_Y;
    m.lathe(top,down,&[(0.,0.024),(0.,0.046),(0.029,0.053),(0.053,0.051),
        (0.088,0.128),(0.097,0.13),(0.1,0.119),(0.078,0.077)],paint);
    m.tube(top+down*0.084,top+down*0.114,0.08,GASKET);
    m.lathe(top,down,&[(0.107,0.056),(0.12,0.061),(0.223,0.059),
        (0.241,0.051),(0.25,0.029),(0.25,0.)],lens);
    for i in 0..6 {
        let r = Quat::from_rotation_y(TAU*i as f32/6.) * Vec3::X;
        let foot=top+r*0.074;
        m.beam(foot+down*0.106,foot+down*0.235,0.009,IRON);
        m.beam(foot+down*0.235,top+r*0.038+down*0.265,0.009,IRON);
    }
    m.tube(top+down*0.26,top+down*0.273,0.043,paint);
}

/// A lipped eyebrow recess hides the top of each pane. Deliberately
/// separate the casing, seal and glass to cast shadows at grazing angles.
pub(in crate::maps::dead_air) fn transom(
    m:&mut Model,p:Vec3,n:Vec3,width:f32,height:f32,lit:bool,blind:u8,
) {
    let a=Vec3::Y.cross(n);
    let h=height*0.5;
    let w=width*0.5;
    m.panel(p,size(n,width,height,0.052),GASKET);
    let pane=p+n*0.028;
    let color=if lit {0xcc935a|GLOW} else {0x273536|Model::MACHINED};
    m.panel(pane,size(n,width-0.07,height-0.052,0.012),color);
    for s in [-1.,1.] {
        m.panel(pane+a*s*(w-0.019),size(n,0.036,height,0.069),PAINT);
        m.panel(pane+Vec3::Y*s*(h-0.013),size(n,width,0.024,0.065),IRON);
    }
    m.panel(pane,size(n,0.023,height-0.012,0.044),IRON);
    // Staggered shutters leave a few warm slits visible through the rain.
    let pitch=(height-0.047)/6.;
    for i in 0..blind {
        let c=p+n*0.063+Vec3::Y*(h-0.022-(i as f32+0.5)*pitch);
        m.add(Cuboid::new(width-0.038,pitch*0.96,0.025).into(),c,
            Quat::from_rotation_y(n.x.atan2(n.z))*Quat::from_rotation_x(-0.35),
            if i==0 {IRON} else {0x4c5352});
    }
    m.panel(p+n*0.079+Vec3::Y*h,size(n,width+0.035,0.026,0.173),GALVANIZED);
}

/// Salvaged steel collar with vulcanized glazing. A horizontal bar and
/// a towel caught in the hinge break the repeated circular silhouette.
pub(in crate::maps::dead_air) fn port(m:&mut Model,p:Vec3,n:Vec3,lit:bool) {
    let a=Vec3::Y.cross(n);
    m.lathe(p,n,&[(-0.023,0.298),(0.012,0.298),(0.019,0.284),(0.019,0.24),
        (0.061,0.235),(0.073,0.205),(0.073,0.175),(0.028,0.175)],BRONZE);
    m.tube(p+n*0.022,p+n*0.037,0.191,if lit {0xe4af74|GLOW}else{0x20282b|Model::MACHINED});
    for i in 0..10 {
        let r=Quat::from_axis_angle(n,i as f32*TAU/10.)*Vec3::Y;
        rivet(m,p+n*0.019+r*0.266,n,0.018,IRON);
    }
    for sign in [-1.,1.] {
        let root=p+Vec3::Y*(0.07*sign)+n*0.066;
        m.beam(root-a*0.18,root+a*0.18,0.013,IRON);
    }
    let latch=p+n*0.06-a*0.226;
    m.tube(latch-Vec3::Y*0.092,latch+Vec3::Y*0.092,0.036,IRON);
}

/// Turned stanchion base, clamp saddles, and a split footplate.
pub(in crate::maps::dead_air) fn stanchion(m:&mut Model,p:Vec3,top:u32) {
    m.panel(p+Vec3::Y*0.228,Vec3::new(0.153,0.047,0.147),IRON);
    m.tube(p+Vec3::Y*0.18,p+Vec3::Y*1.088,0.035,GALVANIZED);
    for (y,r,c) in [(0.237,0.066,IRON),(0.57,0.048,PAINT),(1.057,0.055,top)] {
        let a=p+Vec3::Y*(y-0.038);
        m.tube(a,a+Vec3::Y*0.076,r,c);
    }
}

/// Four fabric bands and a rope grab line around a cork float. The rope
/// dips below the lower band, not a second concentric ring of orange.
pub(in crate::maps::dead_air) fn float(m:&mut Model,p:Vec3,n:Vec3) {
    let a=Vec3::Y.cross(n);
    let cloth=0xded1a6|Model::CLOTH;
    m.hoop(p,n,0.312,0.068,0xa83922);
    for i in 0..4 {
        let q=Quat::from_axis_angle(n,FRAC_PI_2*i as f32+0.16);
        let u=q*a;
        let v=q*Vec3::Y;
        let band=p+u*0.31;
        m.tube(band-v*0.052,band+v*0.052,0.071,cloth);
        m.hose([band,p+u*0.435+v*0.19,p+v*0.435+u*0.19,p+v*0.31],0.011,cloth);
    }
    let clamp=p+Vec3::Y*0.327;
    m.beam(clamp-n*0.123,clamp+n*0.092,0.051,IRON);
}

pub(super) fn marquee_center(side:f32,end:f32)->Vec3 {
    Vec3::new(side*5.06,3.85,end*6.83)
}
