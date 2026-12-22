//! Minimal Myers diff over slices of comparable items.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Equal(usize),
    Delete(usize),
    Insert(usize),
}

pub fn myers<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Op> {
    let n = a.len();
    let m = b.len();
    if n == 0 && m == 0 { return vec![]; }
    if n == 0 { return vec![Op::Insert(m)]; }
    if m == 0 { return vec![Op::Delete(n)]; }

    let max = n + m;
    let offset = max as isize;
    let mut v = vec![0isize; 2 * max + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();

    'outer: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -(d as isize);
        while k <= d as isize {
            let idx = (k + offset) as usize;
            let mut x = if k == -(d as isize)
                || (k != d as isize && v[idx - 1] < v[idx + 1])
            {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while (x as usize) < n && (y as usize) < m
                && a[x as usize] == b[y as usize]
            {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x as usize >= n && y as usize >= m { break 'outer; }
            k += 2;
        }
    }

    let mut ops = Vec::new();
    let mut x = n as isize;
    let mut y = m as isize;
    for d in (1..trace.len()).rev() {
        let v = &trace[d];
        let k = x - y;
        let idx = (k + offset) as usize;
        let prev_k = if k == -(d as isize)
            || (k != d as isize && v[idx - 1] < v[idx + 1])
        {
            k + 1
        } else {
            k - 1
        };
        let prev_x = v[(prev_k + offset) as usize];
        let prev_y = prev_x - prev_k;

        while x > prev_x && y > prev_y {
            ops.push(Op::Equal(1));
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            ops.push(Op::Insert(1));
            y -= 1;
        } else {
            ops.push(Op::Delete(1));
            x -= 1;
        }
    }
    while x > 0 && y > 0 {
        ops.push(Op::Equal(1));
        x -= 1;
        y -= 1;
    }
    ops.reverse();
    coalesce(ops)
}

fn coalesce(ops: Vec<Op>) -> Vec<Op> {
    let mut out: Vec<Op> = Vec::new();
    for op in ops {
        match (out.last_mut(), op) {
            (Some(Op::Equal(n)), Op::Equal(1)) => *n += 1,
            (Some(Op::Delete(n)), Op::Delete(1)) => *n += 1,
            (Some(Op::Insert(n)), Op::Insert(1)) => *n += 1,
            _ => out.push(op),
        }
    }
    out
}
