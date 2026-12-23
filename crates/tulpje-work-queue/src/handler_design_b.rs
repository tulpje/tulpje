use std::{any::TypeId, collections::HashMap};

struct Services;

struct JobA;
struct JobB;

trait Handler<T> {
    fn handle(&self, data: T) -> Result<String, tulpje_framework::Error>;
}

struct HandlerA;
impl Handler<JobA> for HandlerA {
    fn handle(&self, data: JobA) -> Result<String, tulpje_framework::Error> {
        Ok(String::from("success"))
    }
}

struct HandlerB;
impl Handler<JobB> for HandlerB {
    fn handle(&self, data: JobB) -> Result<String, tulpje_framework::Error> {
        Ok(String::from("success"))
    }
}

fn run() -> Result<(), tulpje_framework::Error> {
    let handlers: HashMap<TypeId, Box<dyn Handler>> = HashMap::new();
    handlers.insert(TypeId::of::<JobA>(), Box::new(HandlerA));

    let svc = Services;
    let job: Box<dyn Job<Services>> = Box::new(JobA);

    println!("{:?}", job.handle(svc));
    Ok(())
}
