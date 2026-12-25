use sporm::FromRow;

#[derive(FromRow)]
struct Tuple(i32);

#[derive(FromRow)]
enum Choice {
    A,
}

fn main() {}
