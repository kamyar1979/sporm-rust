use sporm::Result;

struct Main;

#[sporm::database(Main)]
trait Invalid {
    async fn no_result(&self) -> i32;
    async fn no_output(&self);
    fn not_async(&self) -> Result<i32>;
    async fn no_self(a: i32) -> Result<i32>;
    async fn by_value(self) -> Result<i32>;
    async fn pattern(&self, (a, b): (i32, i32)) -> Result<i32>;
    async fn generic<T>(&self, a: T) -> Result<i32>;
    #[sporm(name = "")]
    async fn empty_name(&self) -> Result<i32>;
    #[sporm(function)]
    async fn unknown_option(&self) -> Result<i32>;
    type Output;
}

fn main() {}
