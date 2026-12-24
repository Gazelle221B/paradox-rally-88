use super::*;

/// 揺れる骨と、当たりの球の上限。アイリスは79本と163個。
const MAX_SPRINGS: usize = 128;
const MAX_COLLIDERS: usize = 256;

#[derive(Default)]
pub(super) struct Writer(pub Vec<u8>);
impl Writer {
    fn push<T: Pod>(&mut self, x: T) {
        self.0.extend_from_slice(bytemuck::bytes_of(&x));
    }
    fn len(&mut self, n: usize) {
        self.push(n as u32)
    }
    pub(super) fn list<T: Pod>(&mut self, a: &[T]) {
        self.len(a.len());
        self.0.extend_from_slice(bytemuck::cast_slice(a));
    }
    fn text(&mut self, s: &str) {
        self.list(s.as_bytes());
    }
}
pub(super) struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or("truncated buddy data")?;
        self.0 = b;
        Ok(a)
    }
    fn pod<T: Pod>(&mut self) -> Result<T> {
        Ok(bytemuck::pod_read_unaligned(self.bytes(size_of::<T>())?))
    }
    pub(super) fn u32(&mut self) -> Result<u32> {
        self.pod()
    }
    fn count(&mut self, max: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        if n > max {
            Err("buddy count exceeds limit".into())
        } else {
            Ok(n)
        }
    }
    pub(super) fn list<T: Pod>(&mut self, max: usize) -> Result<Vec<T>> {
        let n = self.count(max)?;
        let source = self.bytes(n.checked_mul(size_of::<T>()).ok_or("size overflow")?)?;
        let mut list = vec![T::zeroed(); n];
        bytemuck::cast_slice_mut(&mut list).copy_from_slice(source);
        Ok(list)
    }
    fn text(&mut self) -> Result<String> {
        String::from_utf8(self.list(512)?).map_err(|_| "invalid buddy text".into())
    }
    pub(super) fn end(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("extra buddy data".into())
        }
    }
}

impl Rig {
    pub(super) fn validate(&self, n: usize) -> Result<()> {
        let nodes = self.nodes.len();
        if !(1..=MAX_NODES).contains(&nodes)
            || self.humanoid.len() > 256
            || self.expressions.len() > 128
            || self.springs.len() > MAX_SPRINGS
            || self.colliders.len() > MAX_COLLIDERS
            || !finite(&self.orientation)
            || self.credit != CREDIT
            || ["hips", "head"]
                .iter()
                .any(|s| !self.humanoid.contains_key(*s))
            || self
                .humanoid
                .iter()
                .any(|(k, &i)| k.is_empty() || k.len() > 512 || i >= nodes)
            || self
                .joints
                .iter()
                .any(|j| j.node >= nodes || !finite(&j.inverse_bind))
        {
            return Err("invalid buddy skeleton or credit".into());
        }
        for node in &self.nodes {
            if !finite(&node.local) {
                return Err("invalid local transform".into());
            }
            let mut p = node.parent;
            let mut depth = 0;
            while let Some(i) = p {
                if i >= nodes || depth >= nodes {
                    return Err("invalid buddy parent chain".into());
                }
                p = self.nodes[i].parent;
                depth += 1;
            }
        }
        for c in &self.colliders {
            if c.node >= nodes
                || !(0.0..=1.).contains(&c.radius)
                || !c.offset.iter().all(|v| v.is_finite())
            {
                return Err("invalid buddy collider".into());
            }
        }
        for s in &self.springs {
            if s.node >= nodes
                || !(0.0..=1.).contains(&s.radius)
                || !(0.0..=4.).contains(&s.stiffness)
                || !(0.0..=1.).contains(&s.drag)
                || !s.gravity.iter().all(|v| v.is_finite())
                || s.colliders.len() > MAX_COLLIDERS
                || s.colliders.iter().any(|&i| i >= self.colliders.len())
            {
                return Err("invalid buddy spring".into());
            }
        }
        let mut total = 0;
        for (key, deltas) in &self.expressions {
            total += deltas.len();
            if key.is_empty()
                || key.len() > 512
                || total > MAX_DIFFS
                || deltas.iter().any(|d| {
                    d.vertex as usize >= n
                        || d.position.iter().any(|v| !v.is_finite() || v.abs() > 5.)
                })
            {
                return Err("invalid expression".into());
            }
        }
        Ok(())
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        let mut w = Writer::default();
        w.text(&self.credit);
        w.push(self.orientation);
        w.len(self.nodes.len());
        for node in &self.nodes {
            w.push(node.parent.map_or(u32::MAX, |n| n as u32));
            w.push(node.local);
        }
        w.len(self.joints.len());
        for j in &self.joints {
            w.len(j.node);
            w.push(j.inverse_bind)
        }
        w.len(self.humanoid.len());
        for (s, &n) in &self.humanoid {
            w.text(s);
            w.len(n)
        }
        w.len(self.colliders.len());
        for c in &self.colliders {
            w.len(c.node);
            w.push(c.offset);
            w.push(c.radius)
        }
        w.len(self.springs.len());
        for s in &self.springs {
            w.len(s.node);
            w.push([s.stiffness, s.drag, s.radius]);
            w.push(s.gravity);
            w.len(s.colliders.len());
            for &i in &s.colliders {
                w.len(i)
            }
        }
        // Per-expression scale preserves very small changes around the mouth.
        w.len(self.expressions.len());
        for (key, deltas) in &self.expressions {
            w.text(key);
            let peak = deltas
                .iter()
                .flat_map(|d| d.position)
                .map(f32::abs)
                .fold(1e-6, f32::max);
            let step = peak / 32767.;
            w.push(step);
            w.len(deltas.len());
            for d in deltas {
                w.push(d.vertex);
                w.push(d.position.map(|v| (v / step).round() as i16));
            }
        }
        Ok(w.0)
    }

    pub(super) fn decode(data: &[u8]) -> Result<Self> {
        let mut r = Reader(data);
        let mut rig = Self {
            credit: r.text()?,
            orientation: r.pod()?,
            ..Default::default()
        };
        for _ in 0..r.count(MAX_NODES)? {
            let p = r.u32()?;
            rig.nodes.push(Node {
                parent: (p != u32::MAX).then_some(p as usize),
                local: r.pod()?,
            });
        }
        for _ in 0..r.count(MAX_JOINTS)? {
            rig.joints.push(Joint {
                node: r.u32()? as usize,
                inverse_bind: r.pod()?,
            });
        }
        for _ in 0..r.count(256)? {
            if rig.humanoid.insert(r.text()?, r.u32()? as usize).is_some() {
                return Err("duplicate bone".into());
            }
        }
        for _ in 0..r.count(MAX_COLLIDERS)? {
            rig.colliders.push(Collider {
                node: r.u32()? as usize,
                offset: r.pod()?,
                radius: r.pod()?,
            });
        }
        for _ in 0..r.count(MAX_SPRINGS)? {
            let node = r.u32()? as usize;
            let [stiffness, drag, radius] = r.pod::<[f32; 3]>()?;
            let gravity = r.pod()?;
            let colliders = r
                .list::<u32>(MAX_COLLIDERS)?
                .into_iter()
                .map(|v| v as usize)
                .collect();
            rig.springs.push(Spring {
                node,
                stiffness,
                drag,
                gravity,
                radius,
                colliders,
            });
        }
        let mut left = MAX_DIFFS;
        for _ in 0..r.count(128)? {
            let key = r.text()?;
            let step = r.pod::<f32>()?;
            if !step.is_finite() || step <= 0. {
                return Err("invalid expression scale".into());
            }
            let n = r.count(left)?;
            left -= n;
            let mut deltas = Vec::new();
            for _ in 0..n {
                let vertex = r.u32()?;
                let position = r.pod::<[i16; 3]>()?.map(|v| f32::from(v) * step);
                deltas.push(Delta { vertex, position });
            }
            if rig.expressions.insert(key, deltas).is_some() {
                return Err("duplicate expression".into());
            }
        }
        r.end()?;
        Ok(rig)
    }
}
