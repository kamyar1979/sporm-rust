#[derive(sporm::DatabaseName)]
struct Main;

#[sporm::database(Main)]
trait Invalid {
    async fn no_result(&self) -> i32;
    async fn no_output(&self);
    fn not_async(&self) -> sporm::Result<i32>;
    async fn no_self(a: i32) -> sporm::Result<i32>;
    async fn by_value(self) -> sporm::Result<i32>;
    async fn pattern(&self, (a, b): (i32, i32)) -> sporm::Result<i32>;
    async fn generic<T>(&self, a: T) -> sporm::Result<i32>;
    #[sporm(name = "")]
    async fn empty_name(&self) -> sporm::Result<i32>;
    #[sporm(function)]
    async fn unknown_option(&self) -> sporm::Result<i32>;
    async fn default_without_option(&self, #[sporm(default)] a: i32) -> sporm::Result<i32>;
    type Output;
}

fn main() {}
