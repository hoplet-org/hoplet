use sqlx::sqlite::SqlitePoolOptions;

#[tokio::test]
async fn machines_legacy_upgrade() -> anyhow::Result<()> {
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await?;
    let migrations = sqlx::migrate!("./migrations");
    migrations.run_to(34, &db).await?;
    sqlx::raw_sql(
        "
        INSERT INTO organizations(id,name,slug) VALUES ('a','A','a'),('b','B','b');
        INSERT INTO servers(id,org_id,name) VALUES ('s','a','local');
        INSERT INTO projects(id,org_id,name,slug) VALUES ('p','a','P','p'),('q','b','Q','q');
        INSERT INTO apps(id,org_id,project_id,name,slug,source_kind,image,webhook_secret)
        VALUES ('app','a','p','Web','web','image','img','sec');
    ",
    )
    .execute(&db)
    .await?;
    migrations.run_to(35, &db).await?;
    sqlx::query("SELECT id FROM migration_runs LIMIT 0")
        .execute(&db)
        .await?;
    migrations.run(&db).await?;
    migrations.run(&db).await?;
    sqlx::raw_sql("INSERT INTO servers(id,org_id,name) VALUES ('t','b','local')")
        .execute(&db)
        .await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM machine_state WHERE lifecycle='ready'")
            .fetch_one(&db)
            .await?,
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT image FROM apps WHERE id='app' AND server_id IS NULL"
        )
        .fetch_one(&db)
        .await?,
        "img"
    );
    sqlx::query("INSERT INTO machine_grants VALUES ('a','s','p')")
        .execute(&db)
        .await?;
    assert!(
        sqlx::query("INSERT INTO machine_grants VALUES ('a','s','q')")
            .execute(&db)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("INSERT INTO machine_grants VALUES ('b','s','q')")
            .execute(&db)
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn machines_runtime_ownership_and_generation() -> anyhow::Result<()> {
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    sqlx::raw_sql("
        INSERT INTO organizations(id,name,slug) VALUES ('a','A','a');
        INSERT INTO projects(id,org_id,name,slug) VALUES ('p','a','P','p');
        INSERT INTO apps(id,org_id,project_id,name,slug,source_kind,image,webhook_secret)
          VALUES ('app','a','p','Web','web','image','img','sec');
        INSERT INTO servers(id,org_id,name,kind) VALUES ('prod','a','prod','remote');
        INSERT INTO machine_state(org_id,server_id,lifecycle,can_run) VALUES ('a','prod','ready',1);
        INSERT INTO machine_grants VALUES ('a','prod','p');
        INSERT INTO app_run_placement VALUES ('app','prod',1);
        INSERT INTO deployments(id,org_id,app_id,status) VALUES ('d1','a','app','running'),('d2','a','app','queued');
        INSERT INTO machine_releases(deployment_id,app_id,server_id,generation,image_ref,route_name,state) VALUES ('d1','app','prod',1,'image','r1','active');
        UPDATE app_run_placement SET generation=2;
    ").execute(&db).await?;
    for sql in [
        "UPDATE app_run_placement SET generation=1",
        "INSERT INTO machine_releases(deployment_id,app_id,server_id,generation,image_ref,route_name,state) VALUES ('d2','app','prod',2,'image','r2','active')",
        "INSERT INTO machine_releases(deployment_id,app_id,server_id,generation,image_ref,route_name,state) VALUES ('d2','app','prod',3,'image','r2','preparing')",
    ] {
        let error = sqlx::query(sql).execute(&db).await.unwrap_err();
        assert!(error.as_database_error().is_some(), "{error}");
    }
    sqlx::query(
        "INSERT INTO machine_releases(deployment_id,app_id,server_id,generation,image_ref,route_name,state) VALUES ('d2','app','prod',2,'image','r2','preparing')",
    )
    .execute(&db)
    .await?;
    Ok(())
}
