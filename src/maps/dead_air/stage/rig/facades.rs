//! The four buildings share a shipping-module footprint. Their inward faces
//! have different uses and different states of repair.
use super::*;
use super::yard::*;

pub(super) fn finish(center:Vec3)->u32 {
    match (center.x<0.,center.z<0.) {
        (true,true)=>0x68463c,  // oxide-red turbine room
        (false,true)=>0x355251, // survey laboratory
        (true,false)=>0x54544a, // grey-green harbour stores
        _=>0x3d4952,
    }
}

pub(super) const NAME_POSITION:Vec3=Vec3::new(0.,3.493,2.556);
pub(super) const LABEL_POSITION:Vec3=Vec3::new(-2.301,1.333,2.679);

pub(super) fn weather_side(m:&mut Model,center:Vec3,n:Vec3) {
    let wall=n*2.47;
    let a=Vec3::Y.cross(n);
    let paint=finish(center);
    let interior=n.z == -center.z.signum();
    // The sheet sits 30 mm behind the proud corners of the welded frame.
    // Break the skirt at the opening, with seams that follow the plate bays.
    let span=if interior {1.616} else {2.84};
    for s in [-1.,1.] {
        let kick=wall+n*0.014+a*(2.874-span*0.5)*s+Vec3::Y*0.164;
        m.panel(kick,Vec3::new(span,0.327,0.038),GASKET);
        m.panel(kick+Vec3::Y*0.156+n*0.021,Vec3::new(span,0.024,0.018),0x373533);
        for i in 0..4 {
            let p=kick+n*0.032+a*span*(i as f32/3.-0.5)*0.906;
            rivet(m,p+Vec3::Y*0.086,n,0.011,IRON);
        }
        let seam=wall+a*(s*2.792);
        m.beam(seam+Vec3::Y*0.31,seam+Vec3::Y*4.277,0.017,0x625046);
        for k in 0..11 {
            rivet(m,seam+Vec3::Y*(0.45+0.374*k as f32)+n*0.011,n,0.012,IRON);
        }
    }
    if interior {
        match (center.x<0.,center.z<0.) {
            (true,true)=>machine_room(m,n),
            (false,true)=>hatch(m,n,paint),
            (true,false)=>stores(m,n),
            (false,false)=>switchboard(m,n),
        }
        breaker(m,n);
        cable_run(m,n,paint);
        let light=n*2.504-a*1.66+Vec3::Y*1.711;
        m.panel(light-n*0.023,Vec3::new(0.628,0.722,0.042),paint);
        for s in [-1.,1.] {
            for t in [-1.,1.] {
                rivet(m,light+a*s*0.266+Vec3::Y*t*0.314,n,0.013,IRON);
            }
        }
        port(m,light,n,center.z>0.);
    }else{
        // Paired blackout slats in the seaward face. Each crew has left
        // different lights on. The lower level stays clear of the perk.
        for s in [-1.,1.] {
            valve(m,wall+a*s*1.98,n,s*n.z*1.446);
            transom(m,n*2.483+a*s*1.716+Vec3::Y*2.823,n,1.294,0.424,s==center.z.signum(),if s>0.{3}else{1});
        }
    }
    nameplate(m,n);
    canopy(m,n,paint);
    enamel_loss(m,n,center.x*0.15+center.z*0.19+1.2*n.z);
}

fn nameplate(m:&mut Model,n:Vec3) {
    let a=Vec3::Y.cross(n);
    let name=n*NAME_POSITION.z+Vec3::Y*NAME_POSITION.y;
    m.bevel(name-n*0.057,Vec3::new(2.562,0.557,0.073),0.014,0x302722);
    m.panel(name-n*0.018,Vec3::new(2.526,0.531,0.019),0x9c8969);
    m.panel(name-n*0.008,Vec3::new(2.467,0.481,0.011),0x211e1b);
    for s in [-1.,1.] {
        for t in [-1.,1.] {
            let nut=name+a*s*1.196+Vec3::Y*t*0.207;
            rivet(m,nut,n,0.02,IRON);
            rivet(m,nut+n*0.009,n,0.009,GALVANIZED);
        }
    }
    for (i,x) in [-1.115,-0.918,-0.226,0.361,0.943].into_iter().enumerate(){
        let p=name+a*x+Vec3::Y*(if i%2==0 {-0.247} else {0.247})-n*0.008;
        sheet::flake(m,p,a*(0.029+0.021*i as f32),n,0.022,0x5e4531);
    }
}

fn canopy(m:&mut Model,n:Vec3,paint:u32){
    let a=Vec3::Y.cross(n);
    let yaw=Quat::from_rotation_y(n.x.atan2(n.z));
    let edge=n*3.126+Vec3::Y*4.185;
    m.add(Cuboid::new(6.204,0.055,0.786).into(),edge-n*0.309+Vec3::Y*0.053,yaw*Quat::from_rotation_x(0.104),paint);
    m.bevel(edge+Vec3::Y*0.041,Vec3::new(6.256,0.107,0.064),0.013,paint);
    m.panel(edge-Vec3::Y*0.014,Vec3::new(6.258,0.017,0.078),0x382d27);
    for x in [-2.674,-1.396,1.396,2.674] {
        let p=n*2.494+a*x+Vec3::Y*4.184;
        let heel=p-Vec3::Y*(if x.abs()>2. {0.592} else {0.289});
        m.beam(p,heel,0.046,IRON);
        m.beam(p,p+n*0.612,0.052,IRON);
        let diag=heel.lerp(p,0.132);
        m.beam(diag,p+n*0.538,0.041,IRON);
        for foot in [diag,p] {
            m.panel(foot,Vec3::new(0.137,0.103,0.044),0x413b34);
            for s in [-1.,1.] {rivet(m,foot+n*0.024+a*0.045*s,n,0.012,STEEL);}
        }
    }
    let feed=n*2.55+Vec3::Y*4.066;
    m.tube(feed-a*2.152,feed+a*2.152,0.014,GASKET);
    for s in [-1.,1.] {
        let p=n*2.838+a*s*2.14+Vec3::Y*3.591;
        let socket=p.with_y(4.153);
        m.tube(socket,socket+Vec3::Y*0.103,0.071,IRON);
        m.tube(p,socket,0.021,BRONZE);
        m.tube(p,p+Vec3::Y*0.064,0.036,IRON);
        m.tube(feed+a*s*2.14,socket-Vec3::Y*0.087,0.014,GASKET);
        pendant(m,p,0x413a30|Model::METAL,WARM);
    }
}

/// Salt spray attacks the bottom seam first. The remaining iron primer is
/// widest on the forward corners and breaks into narrow isolated streaks.
fn enamel_loss(m:&mut Model,n:Vec3,seed:f32) {
    let a=Vec3::Y.cross(n);
    let wall=n*2.47;
    for i in 0..21 {
        let count=i as f32;
        let s=if i%2==0 {-1.} else {1.};
        let age=(seed*0.4+count*6.23).sin().abs();
        let w=0.012+0.053*age*age;
        let y=0.33+(count*1.812+seed).sin().abs().powi(4)*2.67;
        let x=2.553+0.171*(count*2.163+seed).cos();
        let at=wall+a*s*x+Vec3::Y*y;
        let size=0.072+age*0.405;
        sheet::flake(m,at,Vec3::Y*size,n,w,if i%4==0{0xa49475}else{0x56362a});
        if i%3==0 {
            sheet::flake(m,at+n*0.0014+Vec3::Y*size*0.15,Vec3::Y*size*0.558,n,w*0.65,0x70452f|Model::METAL);
        }
    }
}

fn breaker(m:&mut Model,n:Vec3) {
    let a=Vec3::Y.cross(n);
    let p=n*2.531-a*2.365+Vec3::Y*1.488;
    m.bevel(p,Vec3::new(0.709,1.344,0.158),0.025,0x443c30|Model::METAL);
    m.bevel(p+n*0.082,Vec3::new(0.682,1.317,0.035),0.015,GASKET);
    m.bevel(p+n*0.098,Vec3::new(0.669,1.285,0.051),0.016,0x81847b);
    let face=p+n*0.124;
    let tag_center=n*(LABEL_POSITION.z-0.002)+a*LABEL_POSITION.x+Vec3::Y*LABEL_POSITION.y;
    tag(m,tag_center,n,0.34,0.185,GASKET);
    // Knife switch on the side of the breaker with a porcelain pull grip.
    let knife=face-a*0.214+Vec3::Y*0.134;
    m.bevel(knife,Vec3::new(0.104,0.265,0.059),0.013,IRON);
    let handle=knife+n*0.036;
    m.tube(handle-a*0.052,handle+a*0.052,0.033,BRONZE);
    let grip=handle+Vec3::Y*0.079+n*0.062;
    m.beam(handle,grip,0.027,GASKET);
    m.tube(grip-a*0.043,grip+a*0.043,0.023,0x321b12|Model::CERAMIC);
    for y in [-0.251,0.513] {
        let p=face-a*0.214+Vec3::Y*y;
        m.panel(p,Vec3::new(0.088,0.116,0.043),IRON);
        m.tube(p+n*0.022,p+n*0.031,0.026,BRONZE);
        m.tube(p+n*0.028,p+n*0.038,0.018,if y>0. {0xd24f23|GLOW}else{0x6b3217});
    }
    let latch=face+a*0.268-Vec3::Y*0.011;
    m.tube(latch,latch+n*0.035,0.034,BRONZE);
    m.beam(latch+n*0.024,latch+n*0.048-Vec3::Y*0.129,0.025,GASKET);
    for y in [-0.508,-0.102,0.404] {
        let hinge=face-a*0.331+Vec3::Y*y;
        m.tube(hinge-Vec3::Y*0.047,hinge+Vec3::Y*0.047,0.019,IRON);
        m.panel(hinge+a*0.029,Vec3::new(0.062,0.062,0.025),0x65665e);
        rivet(m,hinge+a*0.042+n*0.011,n,0.009,GALVANIZED);
    }
    for y in [-0.582,0.586] {
        let lip=face+a*0.087+Vec3::Y*y;
        m.fastener(lip+a*0.191,n,0.015,GALVANIZED);
        sheet::flake(m,lip,a*0.13,n,0.016,0x5c3a2a);
    }
    let conduit=p-Vec3::Y*0.657;
    let mut last=Vec3::ZERO;
    for i in 0..4 {
        let start=conduit+a*(-0.152+0.087*i as f32);
        let seat=start-Vec3::Y*0.077;
        let curve=seat.with_y(0.359)-a*(0.092+0.019*i as f32);
        let radius=if i==2 {0.023}else{0.018};
        let color=if i==1 {0x694631|Model::METAL}else{GASKET};
        m.tube(start,seat,0.032,BRONZE);
        m.hose([seat,seat-Vec3::Y*0.214,curve+Vec3::Y*0.173,curve],radius,color);
        m.tube(curve,curve.with_y(0.051),radius,color);
        m.tube(curve.with_y(0.023),curve.with_y(0.094),0.032,IRON);
        last=curve;
    }
    let clamp=last+n*0.024-a*0.104;
    m.panel(clamp,Vec3::new(0.308,0.028,0.032),STEEL);
    for s in [-1.,1.] {rivet(m,clamp+n*0.012+a*s*0.136,n,0.012,IRON);}
}

fn cable_run(m:&mut Model,n:Vec3,paint:u32) {
    let a=Vec3::Y.cross(n);
    // Two return paths bend around a pressure gauge. Each bend is a quarter
    // circle fitted with the usual cubic 4/3 tan(π/8) control distance.
    for (x,y,low,inset,length) in [(2.318,2.551,1.004,1.768,0.865),(2.493,2.839,0.898,2.067,0.391)] {
        let bend=0.133;
        let k=bend*0.552285;
        let base=n*2.593+a*x;
        let top=base.with_y(y);
        let bot=base.with_y(low);
        m.tube(bot+Vec3::Y*bend,top-Vec3::Y*bend,0.049,GALVANIZED);
        for (joint,s) in [(top,1.),(bot,-1.)] {
            let u=Vec3::Y*s;
            let from=joint-u*bend;
            let to=joint-a*bend;
            m.hose([from,from+u*k,to+a*k,to],0.049,GALVANIZED);
            m.tube(from-u*0.039,from+u*0.019,0.055,IRON);
            m.tube(to-a*0.039,to+a*0.019,0.055,IRON);
        }
        let end=top-a*length;
        m.tube(top-a*bend,end,0.049,GALVANIZED);
        let valve=bot-a*(x-inset);
        m.tube(bot-a*bend,valve,0.049,GALVANIZED);
        for joint in [valve,end] {
            m.tube(joint-n*0.132,joint+n*0.038,0.057,BRONZE);
            m.tube(joint-n*0.138,joint-n*0.101,0.091,IRON);
        }
        if x>2.4 {
            let riser=end+Vec3::Y*0.292;
            m.hose([end,end-a*0.157,riser-Vec3::Y*0.174-a*0.134,riser-a*0.134],0.049,GALVANIZED);
            let base=riser-a*0.134;
            m.tube(base-n*0.129,base+n*0.027,0.066,BRONZE);
        }
    }
    for y in [1.322,2.337] {
        let clip=n*2.569+a*2.406+Vec3::Y*y;
        m.panel(clip,Vec3::new(0.387,0.042,0.057),IRON);
        for x in [-0.088,0.087] {
            let p=clip+a*x+n*0.022;
            m.tube(p-Vec3::Y*0.031,p+Vec3::Y*0.031,0.059,0x454337|Model::METAL);
            rivet(m,p+n*0.055,n,0.014,GALVANIZED);
        }
    }
    let base=n*2.596+a*1.768;
    m.tube(base,base.with_y(1.588),0.051,GALVANIZED);
    for y in [0.024,0.913,1.363] {
        let p=base+Vec3::Y*y;
        m.tube(p,p+Vec3::Y*0.069,0.069,BRONZE);
    }
    m.tube(base,base+Vec3::Y*0.036,0.122,IRON);
    m.gauge(base+n*0.055+Vec3::Y*1.687,n,0.152);
    let v=base+Vec3::Y*1.005;
    m.tube(v-n*0.068,v+n*0.024,0.104,IRON);
    m.tube(v,v+n*0.132,0.053,BRONZE);
    let hub=v+n*0.126;
    for i in 0..4 {
        let r=Quat::from_axis_angle(n,TAU*i as f32/4.+0.39)*a;
        m.beam(hub,hub+r*0.155+n*0.027,0.016,paint);
    }
    m.hoop(hub+n*0.027,n,0.163,0.017,DANGER);
    rivet(m,hub,n,0.032,GALVANIZED);
}

fn machine_room(m:&mut Model,n:Vec3) {
    let a=Vec3::Y.cross(n);
    // A bent shutter has been lashed back into place. The bright shaft
    // behind it and a slipped lower board are unique to this station.
    let p=n*2.504;
    m.panel(p+Vec3::Y*1.337,Vec3::new(2.661,2.36,0.062),GASKET);
    for i in 0..14 {
        let y=0.337+0.144*i as f32;
        if matches!(i,4|5|6) { continue; }
        m.add(Cuboid::new(2.502,0.139,0.039).into(),p+n*0.051+Vec3::Y*y,
            Quat::from_rotation_x(-n.z*0.184),0x49514d);
    }
    m.panel(p+n*0.033+Vec3::Y*1.04,Vec3::new(2.416,0.323,0.012),0x943413|GLOW);
    for j in 0..12 {
        let crossbar=p+a*((j as f32-5.5)*0.21)+n*0.057;
        m.beam(crossbar+Vec3::Y*0.828,crossbar+Vec3::Y*1.26,0.043,IRON);
    }
    for x in [-1.285,1.285] {
        m.bevel(p+a*x+Vec3::Y*1.311,Vec3::new(0.093,2.369,0.172),0.023,IRON);
    }
    for (y,angle,length,color) in [(0.543,-0.205,2.747,0x69503c),(1.461,0.41,2.914,0x906443),(1.928,-0.064,2.799,0x77583d)] {
        let rot=Quat::from_rotation_z(n.z*angle);
        let c=p+n*(0.1+y*0.028)+Vec3::Y*y;
        m.add(Cuboid::new(length,0.135,0.045).into(),c,rot,color|Model::TIMBER);
        for s in [-1.,1.] {
            let nail=c+rot*a*(length*0.458*s)+n*0.022;
            rivet(m,nail,n,0.015,GALVANIZED);
            rivet(m,nail+rot*(Vec3::Y*0.035-a*0.073*s),n,0.009,IRON);
        }
    }
}

fn hatch(m:&mut Model,n:Vec3,paint:u32) {
    let a=Vec3::Y.cross(n);
    let c=n*2.51+Vec3::Y*1.357;
    m.bevel(c,Vec3::new(1.743,2.366,0.16),0.078,IRON);
    m.bevel(c+n*0.076,Vec3::new(1.573,2.224,0.064),0.029,GASKET);
    m.bevel(c+n*0.104,Vec3::new(1.503,2.148,0.066),0.031,paint);
    port(m,c+n*0.138+Vec3::Y*0.447,n,true);
    for s in [-1.,1.] {
        for y in [-0.75,-0.23,0.66] {
            let dog=c+n*0.148+a*0.749*s+Vec3::Y*y;
            if s<0. {
                m.bevel(dog,Vec3::new(0.259,0.107,0.058),0.019,IRON);
                m.tube(dog-Vec3::Y*0.107,dog+Vec3::Y*0.107,0.039,BRONZE);
            } else {
                m.tube(dog,dog+n*0.059,0.047,IRON);
                let latch=dog+n*0.046;
                m.beam(latch+a*0.127,latch-a*0.176-Vec3::Y*0.058,0.044,BRONZE);
                rivet(m,latch+n*0.018,n,0.026,GALVANIZED);
            }
        }
        let rib=c+a*s*0.467+n*0.136;
        m.beam(rib-Vec3::Y*0.924,rib+Vec3::Y*0.92,0.029,IRON);
    }
    let hub=c-Vec3::Y*0.307+n*0.141;
    m.tube(hub,hub+n*0.084,0.069,IRON);
    m.hoop(hub+n*0.093,n,0.241,0.021,CREAM);
    for i in 0..5 {
        let radial=Quat::from_axis_angle(n,TAU*i as f32/5.)*a;
        m.beam(hub+n*0.061,hub+n*0.093+radial*0.227,0.029,BRONZE);
    }
    rivet(m,hub+n*0.082,n,0.038,GALVANIZED);
    for i in 0..3 {
        let y=0.34+i as f32*0.053;
        m.beam(hub-a*0.316+Vec3::Y*y,hub+a*0.316+Vec3::Y*y,0.02,IRON);
    }
}

fn stores(m:&mut Model,n:Vec3) {
    let a=Vec3::Y.cross(n);
    for s in [-1.,1.] {
        let c=n*2.51+a*s*0.627+Vec3::Y*1.294;
        m.bevel(c,Vec3::new(1.219,2.254,0.091),0.032,0x58594e);
        for i in -6..=6 {
            let p=c+Vec3::Y*(i as f32*0.157)+n*0.037;
            m.beam(p-a*0.536,p+a*0.536,0.039,IRON);
        }
        let rail=c-a*s*0.397+n*0.094;
        m.tube(rail-Vec3::Y*1.096,rail+Vec3::Y*1.096,0.033,STEEL);
        for y in [-0.971,-0.33,0.818] {
            m.panel(rail+Vec3::Y*y,Vec3::new(0.237,0.102,0.079),IRON);
        }
    }
    let latch=n*2.665+Vec3::Y*1.021;
    m.beam(latch-a*0.246,latch+a*0.246,0.066,GALVANIZED);
    m.hoop(latch-Vec3::Y*0.072,n,0.061,0.013,IRON);
    m.bevel(latch-Vec3::Y*0.147,Vec3::new(0.158,0.137,0.087),0.016,BRONZE);
}

fn switchboard(m:&mut Model,n:Vec3) {
    let a=Vec3::Y.cross(n);
    for i in -1..=1 {
        let c=n*2.508+a*(i as f32*0.829)+Vec3::Y*1.241;
        m.bevel(c,Vec3::new(0.786,2.159,0.112),0.031,IRON);
        let face=c+n*0.065;
        for j in 0..5 {
            let rack=face+Vec3::Y*(-0.77+0.377*j as f32);
            m.panel(rack,Vec3::new(0.704,0.336,0.035),0x57605d);
            for x in [-0.305,0.305] {rivet(m,rack+n*0.018+a*x,n,0.016,GALVANIZED);}
            if j==3 {
                m.gauge(rack+n*0.069,n,0.117);
            } else {
                for x in -2..=2 {
                    let slot=rack+a*(x as f32*0.104)+n*0.034;
                    m.panel(slot,Vec3::new(0.057,0.145,0.055),GASKET);
                    m.panel(slot+Vec3::Y*0.106,Vec3::new(0.039,0.02,0.038),if x==i || j==4 {0xcd8a44|GLOW} else {IRON});
                }
            }
        }
    }
}
