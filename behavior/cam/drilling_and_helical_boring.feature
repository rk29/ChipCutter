@cam @drilling @boring
Feature: Drilling Cycles and Helical Bore Milling
  As a CNC Machinist
  I want drilling operations to emit peck and chip-breaking cycles with tip breakthrough and helical bores to compensate inner-arc feedrates with chip-clear retracts
  So that holes are machined accurately to full depth without breaking drills or packing chips

  Scenario: Drilling generates peck and chip-breaking cycles with drill-tip breakthrough compensation for through-holes
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And the operation uses deep-peck-breakthrough
    And a drilling operation with a twist-drill cutter
    And the operation uses chip-breaking-breakthrough
    When I generate toolpaths for the setup
    Then each drilling operation emits its configured drilling cycle with tip breakthrough depth past the bottom of the plate

  Scenario: Helical bore milling applies inner-arc feed compensation and periodic chip-clear retracts for deep bores
    Given a deep-bore-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And the operation uses inner-arc-feed-and-chip-clear
    When I generate toolpaths for the setup
    Then the helical bore toolpath reduces centerline feedrates proportionally to the inner orbit radius
    And the toolpath performs intermediate chip-clear retracts to the retract plane between deep helical stages

  Scenario: Attempting to drill or bore a hole smaller than the assigned cutter diameter fails with a clear error
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a larger-twist-drill cutter
    And a helical-bore operation with a larger-flat-endmill cutter
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error
