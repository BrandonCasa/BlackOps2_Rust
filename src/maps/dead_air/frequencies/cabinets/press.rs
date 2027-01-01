//! Smooth pressings for the vending cabinets. A die can be used to roll a
//! lip, cut a recess right through a panel or bound a curved dial face.
//! The path is measured on the front plane, with depth measured toward +Z.
use super::Model;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::f32::consts::FRAC_PI_2;

#[derive(Clone, Copy)]
pub(super) struct Die {
    mid: Vec2,
    half: Vec2,
    lower: f32,
    upper: f32,
    crown: f32,
}

#[derive(Clone,Copy)]
struct Point {
    p: Vec3,
    n: Vec3,
    uv: Vec2,
}

#[derive(Default)]
struct Sheet {
    positions: Vec<[f32;3]>,
    normals: Vec<[f32;3]>,
    uv: Vec<[f32;2]>,
    indices: Vec<u32>,
}

impl Sheet {
    fn vertex(&mut self, point:Point) {
        self.positions.push(point.p.to_array());
        self.normals.push(point.n.to_array());
        self.uv.push(point.uv.to_array());
    }

    fn band(&mut self, inside: &[Point], outside:&[Point]) {
        assert_eq!(inside.len(),outside.len());
        let start=self.positions.len() as u32;
        for i in 0..inside.len() {
            self.vertex(inside[i]);
            self.vertex(outside[i]);
            let a=start+2*i as u32;
            let b=start+2*((i+1)%inside.len()) as u32;
            self.indices.extend([a,a+1,b,b,a+1,b+1]);
        }
    }

    fn mesh(self)->Mesh {
        Mesh::new(PrimitiveTopology::TriangleList,RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION,self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL,self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0,self.uv)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

impl Die {
    pub(super) fn new(x:f32,y:f32,width:f32,height:f32,radius:f32) -> Self {
        Self{mid:Vec2::new(x,y),half:0.5*Vec2::new(width,height),
            lower:radius,upper:radius,crown:0.}
    }

    pub(super) fn shoulder(mut self,radius:f32) -> Self {
        self.upper=radius;
        self
    }

    pub(super) fn arch(mut self, rise:f32) -> Self {
        self.crown=rise;
        self
    }

    /// Parallel loops share corner normals. An arched head is a quadratic
    /// curve with its tangent carried through both upper corner radii.
    fn loop_at(self, spread:f32, depth:f32, profile_normal:Vec2) -> Vec<Point> {
        let mut ring=Vec::with_capacity(64);
        let mut point=|pos:Vec2,edge:Vec2,high:bool| {
            let rise=if high {self.crown} else {0.};
            let k=pos.x/self.half.x;
            let bent=Vec2::new(pos.x,pos.y+rise*(1.-k*k));
            let slope=-2.*k*rise/self.half.x;
            let side=Vec2::new(edge.x-edge.y*slope,edge.y).normalize();
            let p=(self.mid+bent+spread*side).extend(depth);
            let n=(profile_normal.x*side).extend(profile_normal.y);
            let uv=Vec2::splat(0.5)+0.5*pos/self.half;
            ring.push(Point{p,n,uv});
        };
        for corner in 0..4 {
            let high=corner==1 || corner==2;
            let r=if high {self.upper} else {self.lower};
            let side=if corner<2 {1.} else {-1.};
            let sign=Vec2::new(side,if high {1.} else {-1.});
            let center=sign*(self.half-Vec2::splat(r));
            // All pressings share the same stations for joining unlike radii.
            let steps=10;
            for i in 0..=steps {
                let angle=(corner as f32-1.+i as f32/steps as f32)*FRAC_PI_2;
                let n=Vec2::from_angle(angle);
                point(center+r*n,n,high);
            }
            if corner==1 && self.crown!=0. {
                for i in 1..24 {
                    point(Vec2::new(center.x*(1.-i as f32/12.),self.half.y),Vec2::Y,true);
                }
            }
        }
        ring
    }

    /// The profile is (spread from the die, depth). Increasing spread
    /// produces a viewer-facing surface. The reverse order forms its back.
    pub(super) fn rim(self,m:&mut Model,profile:&[(f32,f32)],paint:u32) {
        let mut sheet=Sheet::default();
        let normals:Vec<_>=profile.windows(2).map(|w|{
            let [(a,b),(c,d)]=[w[0],w[1]];
            Vec2::new(b-d,c-a).normalize()
        }).collect();
        for (i,pair) in profile.windows(2).enumerate() {
            let face=normals[i];
            let normal=|j| match normals.get(j) {
                Some(q) if face.dot(*q)>0.35 => (face+*q).normalize(),
                _=>face,
            };
            let [(a,b),(c,d)]=[pair[0],pair[1]];
            let mut inside=self.loop_at(a,b,normal(i.wrapping_sub(1)));
            let mut outside=self.loop_at(c,d,normal(i+1));
            // This continuous rollover has no cut edge running through it.
            // Keep the shader's rim wear away from both UV seams.
            for v in inside.iter_mut().chain(&mut outside) {
                v.uv=Vec2::splat(0.25)+v.uv*0.5;
            }
            sheet.band(&inside,&outside);
        }
        m.add(sheet.mesh(),Vec3::ZERO,Quat::IDENTITY,paint);
    }

    pub(super) fn fill(self,m:&mut Model,z:f32,back:bool,paint:u32) {
        let mut sheet=Sheet::default();
        let n=if back {-1.} else {1.};
        sheet.vertex(Point{p:self.mid.extend(z),n:Vec3::Z*n,uv:Vec2::splat(0.5)});
        let contour=self.loop_at(0.,z,n*Vec2::Y);
        let count=contour.len() as u32;
        for (i,p) in contour.into_iter().enumerate() {
            sheet.vertex(p);
            let a=1+i as u32;
            let b=1+a%count;
            sheet.indices.extend(if back {[0,b,a]} else {[0,a,b]});
        }
        m.add(sheet.mesh(),Vec3::ZERO,Quat::IDENTITY,paint);
    }

    pub(super) fn opening(self,m:&mut Model,aperture:Self,z:f32,paint:u32) {
        let outside=self.loop_at(0.,z,Vec2::Y);
        let mut inside=aperture.loop_at(0.,z,Vec2::Y);
        for v in &mut inside {
            v.uv=Vec2::splat(0.5)+0.5*(v.p.truncate()-self.mid)/self.half;
        }
        let mut sheet=Sheet::default();
        sheet.band(&inside,&outside);
        m.add(sheet.mesh(),Vec3::ZERO,Quat::IDENTITY,paint);
    }
}
