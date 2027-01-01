//! The operator prints card stock and stencils from one alphabet. Keep the
//! thin transfers separate from ship steel so they share the atlas in one draw.
use super::*;
use crate::{
    gameplay::SessionEntity,
    maps::dead_air::{BUILDINGS,CARGO,stamps::{Ink,Plate}},
};

const BONE:u32 = 0xf5e1b8 | Model::CERAMIC;
const BUFF:u32 = 0xcda759 | Model::CERAMIC;
const GREEN:u32 = 0xa2d5c2 | Model::CERAMIC;

fn facing(n:Vec3)->Quat { Quat::from_rotation_y(n.x.atan2(n.z)) }

pub(in crate::maps::dead_air::stage) fn markings(
    commands:&mut Commands, meshes:&mut Assets<Mesh>, ink:&Ink,
) {
    let mut deck=Plate::default();
    for side in [-1.,1.] {
        for end in [-1.,1.] {
            let n=Vec3::Z*end;
            let board=yard::marquee_center(side,end)+n*0.073;
            let word=if side<0. {"THEATRE"} else {"WARD"};
            let out=Vec3::X*side;
            deck.text(board-out*0.197,facing(n),0.39,BONE,word);
            let arrow=if side==end {">"} else {"<"};
            deck.reverse(board+out*1.136,facing(n),0.4,if side<0. {BUFF} else {GREEN},arrow);
        }
    }
    deck.text(Vec3::new(0.,4.,-20.065),Quat::IDENTITY,0.68,BONE,"UPLINK");
    // Freight manifests fit on the unobstructed end doors, never under a
    // weapon locker or perk machine on the long sides of the container.
    for (i,base) in CARGO.into_iter().enumerate() {
        for normal in [Vec3::X,Vec3::NEG_X] {
            let right=Vec3::Y.cross(normal);
            let p=base+normal*1.491+right*0.317+Vec3::Y*1.233;
            let rot=facing(normal);
            deck.reverse(p+Vec3::Y*0.083,rot,0.054,BONE,&format!("S09-{}{}",31+i,if normal.x>0. {"A"} else {"B"}));
            deck.reverse(p,rot,0.04,BONE,"GROSS 2060 KG");
            deck.reverse(p-Vec3::Y*0.064,rot,0.034,BONE,"KEEP SEALED");
        }
    }
    commands.spawn((SessionEntity,Name::new("Deck transfers"),deck.finish(meshes,ink)));
    for (i,base) in BUILDINGS.into_iter().enumerate() {
        let mut labels=Plate::default();
        let (name,_)=station_id(base);
        for n in [Vec3::Z,Vec3::NEG_Z] {
            let a=Vec3::Y.cross(n);
            let position=|local:Vec3|base+n*local.z+a*local.x+Vec3::Y*local.y;
            let p=position(facades::NAME_POSITION);
            let rot=facing(n);
            labels.text(p,rot,0.353,BONE,&format!("{name} 0{}",i+1));
            if n.z == -base.z.signum() {
                let warning=position(facades::LABEL_POSITION);
                labels.reverse(warning+Vec3::Y*0.048,rot,0.042,BUFF,"! DANGER !");
                labels.text(warning-Vec3::Y*0.012,rot,0.024,BONE,"DISCONNECT SUPPLY");
                labels.text(warning-Vec3::Y*0.049,rot,0.024,BONE,"BEFORE OPENING");
            }
        }
        let n=Vec3::NEG_X*base.x.signum();
        let locker=base+n*3.122+Vec3::Y*3.78;
        labels.text(locker,facing(n),0.37,BONE,["RELAY","SIREN","M14","MP40"][i]);
        commands.spawn((SessionEntity,Name::new("Station enamel lettering"),labels.finish(meshes,ink)));
    }
}
