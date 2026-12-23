@setups @rotary
Feature: Canonical Multi-Part Placement Resolution, Mirrored Part Bounds, and Rotary Heights Readouts
  As a CNC Machinist
  I want multi-model inclusion rules, mirrored part bounds in the 3D transform gizmo, and square-stock rotary outer radius readouts to come from one canonical calculation
  So that new models are not unexpectedly included, mirrored gizmo pivots sit on the actual part, and rotary Heights displays match the real cutting envelope

  @ignore
  Scenario: Importing a new part model into a setup with explicit placements keeps it excluded consistently
    Given a multi-model project whose active setup has explicit part placements for the first model
    When I import a second part model into the project
    Then effective setup part resolution marks the second part model as excluded
    And the setup part placement list shows the second part model as excluded

  @ignore @gui
  Scenario: Mirroring a patterned part aligns the 3D transform gizmo pivot and picker bounds
    Given an open desktop workspace with a multi-part setup
    And a variable "offset_x" with an arbitrary value between 15.0 and 40.0
    And a patterned part instance placed at X offset $offset_x mm
    When I mirror the patterned part instance across X in the Setup Inspector
    Then the 3D transform gizmo pivot matches the mirrored part bounds center within 0.01 mm
    And the mirrored part viewport picker bounds match the canonical posed part bounds within 0.01 mm

  @ignore @gui
  Scenario: Rotary Heights inspector displays circumscribed corner radius for square box stock
    Given an open desktop workspace
    And a variable "bar_width" with an arbitrary value between 16.0 and 32.0
    And a 4th-axis rotary setup with square box stock of width $bar_width mm
    And a rotary-finishing operation using stock-top outer height
    When I inspect the Heights tab for the active rotary operation
    Then the Heights tab displays outer radius matching the circumscribed corner radius of $bar_width mm square stock within 0.05 mm
    And the Operation Inspector stays within 1 px drift across 10 frames
