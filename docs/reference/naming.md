> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Naming

HRC's own code is one obfuscated jar: 986 classes named `a`..`rz`. The pipeline
gives everything a unique name that keeps the original:

| Kind | Generated name | Meaning |
|---|---|---|
| class | `C_hG_` | obfuscated class `hG` (an underscore follows each capital) |
| field | `a_int`, `a_hF_` | obfuscated field `a` of that type |
| method | `m693_a` | obfuscated method `a`; the number is unique per override group |

To rename, add a line to `re/names.tsv` and run `re/tools/build.sh`:

    class  lv HandEvaluator7
    field  lv a [S table
    method lv a (J)S evaluate

Descriptors are JVM descriptors as listed in `re/build/index.tsv`.
