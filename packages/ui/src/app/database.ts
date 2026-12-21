export function restoreBehaviorNote(engine: 'postgres' | 'mysql' | 'mariadb' | 'mongodb' | 'redis'): string {
  switch (engine) {
    case 'postgres':
      return 'Applies this archive with pg_restore --clean, overwriting objects included in the dump. Tables or other objects created after this backup can remain.'
    case 'mysql':
    case 'mariadb':
      return 'Replays the dump SQL, overwriting tables and objects included in the backup. Tables or other objects created after this backup can remain.'
    case 'mongodb':
      return 'Applies this archive with mongorestore --drop, overwriting collections included in the backup. Collections created after this backup can remain.'
    default:
      return 'Overwrites objects included in this backup. Objects created after this backup can remain.'
  }
}
