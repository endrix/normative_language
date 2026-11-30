// A test helper with no PTO-TEST record: discovery does not read it, so this
// unit never reaches the graph.
// PTO-UNIT: {"id":"PTO-TILE-HELPER","surface":"tile","classification":["helper"],"depends_on":[]}
func helper() => integer
begin
    return 0;
end;
