use thiserror::Error;

#[derive(Debug, Error)]
pub enum SpeedDeckError {
    #[error("节点数据校验失败: {0}")]
    NodeValidation(String),

    #[error("节点不存在: {0}")]
    NodeNotFound(String),

    #[error("禁止访问非公网地址: {0}")]
    ForbiddenTarget(String),

    #[error("网络请求失败: {0}")]
    Network(String),

    #[error("测速会话初始化失败: {0}")]
    Session(String),

    #[error("任务已在运行中: {0}")]
    TaskAlreadyRunning(String),

    #[error("任务已取消")]
    Cancelled,

    #[error("达到流量上限 ({0} MB)")]
    TrafficLimitReached(u64),

    #[error("参数无效: {0}")]
    InvalidConfig(String),

    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON 解析错误: {0}")]
    Json(#[from] serde_json::Error),

    #[error("回滚失败: {0}")]
    RollbackUnavailable(String),
}

pub type Result<T> = std::result::Result<T, SpeedDeckError>;
