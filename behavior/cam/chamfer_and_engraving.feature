@cam @chamfer @engraving
Feature: Edge Chamfering and Curve Trace Engraving
  As a CNC Machinist
  I want edge chamfering to break edges cleanly clear of adjacent lower floors and curve trace engraving to follow single-line strokes accurately
  So that deburred edges stay gouge-free and engraved markings match the drawn strokes

  Scenario: Edge chamfering machines chamfers cleanly clear of adjacent floors
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a edge-chamfer operation with a chamfer-mill cutter
    When I generate toolpaths for the setup
    Then the chamfer toolpath cuts along the offset upper edge at the exact chamfer tip depth strictly above the adjacent lower floor

  Scenario: Curve trace engraving follows open single-line strokes at the configured cutting depth
    Given a pure-2d setup with rectangular-box stock
    And a curve-trace operation with a v-bit cutter
    When I generate toolpaths for the setup
    Then the engraving toolpath traces every open stroke along its centerline at the configured cutting depth and retracts between strokes
