impl database_runtime::WritableCte for diesel::query_builder::SqlQuery {
    const WRITE: database_runtime::CteWrite = database_runtime::CteWrite::Update;
}
