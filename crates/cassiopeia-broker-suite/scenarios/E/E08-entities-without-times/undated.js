db.entities.insertMany([1, 2].map(function (n) {
  return {_id: {id: 'x-' + n, type: 'Vehicle', servicePath: '/'}, attrNames: ['speed'], attrs: {speed: {type: 'Number', value: 50 + n, mdNames: []}}, lastCorrelator: 'broker-suite'};
}));
