@cam @drilling @boring
Feature: Drilling Cycles and Helical Bore Milling
  As a CNC Machinist
  I want drilling operations to emit peck and chip-breaking cycles with tip breakthrough and helical bores to compensate inner-arc feedrates with chip-clear retracts
  So that holes are machined accurately to full depth without breaking drills or packing chips

  Scenario: Drilling generates peck and chip-breaking cycles with drill-tip breakthrough compensation for through-holes
    Given a setup with a through-hole plate configured with deep peck drilling and chip-breaking drilling operations with drill-tip breakthrough enabled
    When I generate toolpaths for the setup
    Then each drilling operation emits its configured drilling cycle with tip breakthrough depth past the bottom of the plate

  Scenario: Helical bore milling applies inner-arc feed compensation and periodic chip-clear retracts for deep bores
    Given a setup with a deep cylindrical bore configured for helical bore milling with inner-arc feed compensation and a chip-clear retract depth
    When I generate toolpaths for the setup
    Then the helical bore toolpath reduces centerline feedrates proportionally to the inner orbit radius
    And the toolpath performs intermediate chip-clear retracts to the retract plane between deep helical stages

  Scenario: Attempting to drill or bore a hole smaller than the assigned cutter diameter fails with a clear error
    Given a setup with drilling and helical boring operations targeting a hole smaller than the assigned cutter diameter
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails for both operations with a clear error stating the hole is smaller than the cutter
