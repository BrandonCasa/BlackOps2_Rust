//! Formed sheet stock. The shutter is thin enough to buckle across several
//! slats. Place those dents directly in the surface. A procedural rust tint
//! alone can't deflect a specular highlight around a crease.
use super::*;
use bevy::mesh::{Indices, PrimitiveTopology};

/// A patch with sampled normals. Columns come first in the cross product.
pub(super) fn patch(cols:usize, rows:usize, at:impl Fn(usize,usize)->Vec3)->Mesh {
    assert!(cols>0 && rows>0);
    let stride=cols+1;
    let count=stride*(rows+1);
    let mut points=Vec::with_capacity(count);
    let mut uv=Vec::with_capacity(count);
    let mut indices=Vec::with_capacity(rows*cols*6);
    for y in 0..=rows {
        for x in 0..=cols {
            let i=(y*stride+x) as u32;
            points.push(at(x,y));
            uv.push([x as f32/cols as f32,y as f32/rows as f32]);
            if x<cols && y<rows {
                let j=i+stride as u32;
                indices.extend([i,i+1,j,j,i+1,j+1]);
            }
        }
    }
    let normals=points.iter().enumerate().map(|(i,_)| {
        let x=i%stride;
        let y=i/stride;
        let u=points[i+usize::from(x!=cols)]-points[i-usize::from(x!=0)];
        let v=points[i+stride*usize::from(y!=rows)]-points[i-stride*usize::from(y!=0)];
        u.cross(v).normalize().to_array()
    }).collect::<Vec<_>>();
    Mesh::new(PrimitiveTopology::TriangleList,default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION,points.into_iter().map(|p|p.to_array()).collect::<Vec<_>>())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL,normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0,uv)
        .with_inserted_indices(Indices::U32(indices))
}

// Small scales of exposed primer at plate edges, along dents and beneath
// bolt heads. Keep them sparse and taper the ends to a few millimetres.
// A local deterministic seed keeps the cuts stable across launches.
pub(super) fn flake(m:&mut Model,p:Vec3,along:Vec3,n:Vec3,width:f32,paint:u32) {
    let across=n.cross(along).normalize();
    let mut seed=(p.x*313. + p.z*643. + p.y*631.).abs().to_bits();
    let mut unit=|| {
        seed=seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed>>8) as f32/16_777_216.
    };
    let cells=(along.length()*94.).ceil().clamp(5.,38.) as usize;
    let mut bounds=Vec::with_capacity(cells+1);
    let mut delta=0.;
    for i in 0..=cells {
        let s=i as f32/cells as f32;
        let grain=(PI*s).sin().max(0.025);
        let span=(0.1+0.94*unit())*width*grain;
        delta=(delta+unit()-0.51)*0.64;
        bounds.push((s,delta*width,span));
    }
    let shape=patch(cells,1,|i,j|{
        let (s,mid,r)=bounds[i];
        along*s+across*(mid+r*(2.*j as f32-1.))
    });
    m.add(shape,p+n*0.0017,Quat::IDENTITY,paint);
}

/// Continuous rolled profile, with a line of impact travelling diagonally
/// through neighbouring strips. Local +Z faces the operator.
pub(super) fn shutter(m:&mut Model,n:Vec3) {
    let width=2.324;
    let yaw=Quat::from_rotation_y(n.x.atan2(n.z));
    let pitch=0.124;
    for i in 0..23 {
        let level=0.074+i as f32*pitch;
        let fold=[(0.,0.002),(0.007,0.013),(0.013,0.018),(0.025,0.021),
            (0.083,0.019),(0.097,0.026),(0.105,0.027),(0.116,0.019),(0.122,0.001)];
        let profile=patch(30,fold.len()-1,|x,j| {
            let x=width*(x as f32/30.-0.5);
            let (dy,dz)=fold[j];
            let y=level+dy;
            let crease=(y-1.287-0.415*x).abs();
            let crush=(-crease*13.).exp()*(-((x-0.664)*2.042).powi(2)).exp();
            let belly=0.003*(i as f32*3.73).sin()*(1.-(2.*x/width).powi(2));
            Vec3::new(x,dy+crush*0.018,dz+crush*0.054+belly)
        });
        let paint = [0x747875,0x747774,0x6f726e,0x727571,0x777872][i%5];
        m.add(profile,n*2.506+Vec3::Y*level,yaw,paint|Model::METAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    #[test]
    fn shutter_normals_face_the_observer_on_both_sides_of_the_deck() {
        for n in [Vec3::Z,Vec3::NEG_Z] {
            let mut model=Model::default();
            shutter(&mut model,n);
            let mesh=model.build();
            let Some(VertexAttributeValues::Float32x3(normals))=mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!() };
            assert!(normals.iter().all(|&normal| Vec3::from(normal).dot(n)>0.05));
            let Some(VertexAttributeValues::Float32x3(points))=mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            for &point in points {
                let p=Vec3::from(point);
                assert!(p.x.abs()<1.17 && (0.069..2.962).contains(&p.y));
                assert!((2.499..2.59).contains(&p.dot(n)));
            }
        }
    }
}
