fn main() {
    let two = add(1, 1);
    println!("{:?}", two);
}

fn add(a: i32, b: i32) -> i32 {
    a + b
}