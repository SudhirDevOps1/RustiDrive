; Fallback only. The CI passes /DAppVersion=<version>; this keeps local builds working.
#ifndef AppVersion
  #define FallbackVersion "1.0.0"
#else
  #define FallbackVersion AppVersion
#endif
#ifndef RustTargetDir
  #define RustTargetDir "..\target\release"
#endif
