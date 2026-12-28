use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use tulpje_work_queue::{Handler, Info, Task};

#[derive(Debug, Deserialize, Serialize, Hash)]
pub struct UpdateSystem {
    uuid: Uuid,
}

impl Task for UpdateSystem {
    fn name() -> &'static str {
        "update_system"
    }
}

pub(crate) struct UpdateSystemHandler {
    db: PgPool,
}

#[async_trait::async_trait]
impl Handler<UpdateSystem> for UpdateSystemHandler {
    async fn handle(
        &self,
        data: UpdateSystem,
        info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        Ok("".into())
    }
}
