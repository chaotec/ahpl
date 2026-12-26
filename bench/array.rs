fn main(){ let n = 500000usize; let mut a = vec![0i64; n]; for i in 0..n { a[i] = i as i64; } let mut s: i64 = 0; for i in 0..n { s += a[i]*3+1; } println!("{}", s); }
