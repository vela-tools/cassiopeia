var t = T(S - 1);
var docs = [];
for (var n = 10; n >= 1; n--) {
  var id = 't-' + ('0' + n).slice(-2);
  ['Tram', 'Auto'].forEach(function (type) {
    docs.push({_id: {id: id, type: type, servicePath: '/'}, attrNames: ['line'], attrs: {line: {type: 'Text', value: type + ' ' + id, creDate: t, modDate: t, mdNames: []}}, creDate: t, modDate: t, lastCorrelator: 'broker-suite'});
  });
}
db.entities.insertMany(docs);
