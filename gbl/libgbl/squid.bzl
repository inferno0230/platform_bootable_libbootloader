"""
Experiment for rust doc test
"""

def _readme_test_rule_impl(ctx):
    print("Beholding", ctx.label)
    out_file = ctx.actions.declare_file("%s.squid" % ctx.attr.name)
    in_files = ctx.files.deps
    print("Input files: ", in_files)
    args = ctx.actions.args()
    args.add_joined(
        "--in",
        in_files,
        join_with=",",
    )
    args.add(
        "--out",
        out_file,
    )
    ctx.actions.run_shell(
        inputs=in_files,
        outputs=[out_file],
        command="""

while [[ $# -gt 0 ]]; do
  case $1 in
    --in)
      INPUT=$2
      shift
      shift
      ;;
    --out)
      OUTPUT=$2
      shift
      shift
      ;;
    *)
      echo "Unexpected argument: $1"
      exit 1
      ;;
  esac
done

echo $INPUT > $OUTPUT
""",
        arguments=[args],
    )
    return [DefaultInfo(files = depset([out_file]))]

readme_test_rule = rule(
    implementation = _readme_test_rule_impl,
    attrs = {
        "armor_class": attr.int(),
        "deps": attr.label_list(allow_files=[".rs"]),
    },
)
