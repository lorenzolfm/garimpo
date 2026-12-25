ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/(garimpo\.admin\.v1\.AdminService'
      || '|garimpo\.v1\.(ControlService|DataSourcesService|LoopsService|ObservabilityService'
      || '|ProjectAnalysisService|ProjectsService|RunsService|SchedulesService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );

ALTER DOMAIN admin_permission_method
  DROP CONSTRAINT admin_permission_method_of_a_permissioned_rpc;

ALTER DOMAIN admin_permission_method
  ADD CONSTRAINT admin_permission_method_of_a_permissioned_rpc CHECK (
    VALUE IN (
      '/garimpo.admin.v1.AdminService/GrantPermission',
      '/garimpo.admin.v1.AdminService/RevokePermission',
      '/garimpo.admin.v1.AdminService/ListPermissions',
      '/garimpo.admin.v1.AdminService/SetCronEnabled',
      '/garimpo.admin.v1.AdminService/ListCrons',
      '/garimpo.v1.ControlService/CreatePairingToken',
      '/garimpo.v1.ControlService/ListWorkers',
      '/garimpo.v1.ControlService/ListCacheMachines',
      '/garimpo.v1.ControlService/UpdateWorker',
      '/garimpo.v1.ControlService/RevokeWorker',
      '/garimpo.v1.ControlService/ListProjects',
      '/garimpo.v1.ControlService/ListUndeclaredRepos',
      '/garimpo.v1.ControlService/UpsertProject',
      '/garimpo.v1.ControlService/UpsertProjectSecret',
      '/garimpo.v1.ControlService/SaveProjectSecret',
      '/garimpo.v1.ControlService/ListProjectSecrets',
      '/garimpo.v1.ControlService/DeleteProjectSecret',
      '/garimpo.v1.ControlService/ListNotifyChannels',
      '/garimpo.v1.ControlService/CreateNotifyChannel',
      '/garimpo.v1.ControlService/UpdateNotifyChannel',
      '/garimpo.v1.ControlService/DeleteNotifyChannel',
      '/garimpo.v1.ControlService/TestNotifyChannel',
      '/garimpo.v1.ControlService/ListRuns',
      '/garimpo.v1.ControlService/GetRun',
      '/garimpo.v1.ControlService/ListRunAnnotations',
      '/garimpo.v1.ControlService/GetDispatchInputs',
      '/garimpo.v1.ControlService/TriggerRun',
      '/garimpo.v1.ControlService/CancelRun',
      '/garimpo.v1.ControlService/RerunRun',
      '/garimpo.v1.ControlService/RerunJob',
      '/garimpo.v1.ControlService/WatchRun',
      '/garimpo.v1.ControlService/GetJobTestTimings',
      '/garimpo.v1.ControlService/StreamJobLogs',
      '/garimpo.v1.ControlService/GetProjectPerformance',
      '/garimpo.v1.ControlService/GetFailureTrend',
      '/garimpo.v1.ControlService/ListInsights',
      '/garimpo.v1.ControlService/CreateInsight',
      '/garimpo.v1.ControlService/SweepInsights',
      '/garimpo.v1.ControlService/HandoffInsight',
      '/garimpo.v1.ControlService/DismissInsight',
      '/garimpo.v1.ControlService/ListWebhookDeliveries',
      '/garimpo.v1.ControlService/GetWebhookDelivery',
      '/garimpo.v1.ControlService/ReplayWebhookDelivery',
      '/garimpo.v1.ProjectsService/UpsertDomainProject',
      '/garimpo.v1.ProjectsService/SyncProjectConfig',
      '/garimpo.v1.ProjectsService/ListDomainProjects',
      '/garimpo.v1.ProjectsService/GetProject',
      '/garimpo.v1.ProjectsService/SetProjectEnabled',
      '/garimpo.v1.ProjectsService/SetTargetEnabled',
      '/garimpo.v1.RunsService/TriggerRun',
      '/garimpo.v1.RunsService/CancelRun',
      '/garimpo.v1.RunsService/ListRuns',
      '/garimpo.v1.RunsService/GetRun',
      '/garimpo.v1.RunsService/ListArtifacts',
      '/garimpo.v1.RunsService/AcknowledgeCrash',
      '/garimpo.v1.RunsService/GetArtifactPayload',
      '/garimpo.v1.RunsService/GetRunFuzzSummary',
      '/garimpo.v1.RunsService/GetProjectFuzzing',
      '/garimpo.v1.RunsService/GetProjectFuzzSummary',
      '/garimpo.v1.RunsService/GetCrashReport',
      '/garimpo.v1.RunsService/ListMutationJobs',
      '/garimpo.v1.RunsService/GetMutationReport'
    )
  );
