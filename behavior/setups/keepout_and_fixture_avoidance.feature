@setups @workholding @keepout
Feature: Automatic Rapid Fixture Avoidance and Keep-Out Region Enforcement
  As a CNC Machinist
  I want automatic rapid lifts over clamps, setup fixture trimming that ignores spoilboards beneath the stock, keep-out region exclusion across 2D, 3D, and rotary operations, and indexed rotary fixture orientation awareness
  So that workholding clamps and keep-out zones are protected automatically without blocking valid cuts

  Scenario: Automatic rapid fixture avoidance lifts rapid moves safely over intermediate clamps to prevent fixture collisions
    Given a setup with multiple drilled holes and a toe clamp positioned across the rapid path between holes
    When I generate toolpaths with automatic rapid fixture avoidance disabled
    And I simulate the setup with automatic rapid fixture avoidance disabled
    And I generate toolpaths with automatic rapid fixture avoidance enabled
    And I simulate the setup with automatic rapid fixture avoidance enabled
    Then disabling automatic rapid fixture avoidance inserts zero rapid lifts and reports a fixture collision
    And enabling automatic rapid fixture avoidance lifts rapid moves over the clamp with zero fixture collisions

  Scenario: Enabling Avoid All Setup Fixtures trims 2.5D and 3D cutting moves around clamps while ignoring a spoilboard beneath the stock
    Given 2.5D and 3D setups with workholding clamps overlapping the machining zone, a spoilboard beneath the stock, and Avoid All Setup Fixtures enabled
    When I generate toolpaths for the fixture-trimmed 2.5D and 3D setups
    And I simulate the fixture-trimmed 2.5D and 3D setups
    Then cutting passes remove expected material while ignoring the spoilboard beneath the stock
    And fixture-trimmed simulations report zero fixture collisions or rapid crashes
    And stock simulation reports zero critical crashes or gouges

  Scenario: Keep-out regions exclude blocked segments across contour, V-Carve, drilling, 3D surfacing, and 3D edge deburring operations
    Given contour, V-Carve, drilling, 3D surfacing, and 3D edge deburring operations paired with sketched keep-out regions
    When I generate toolpaths for all keep-out protected operations
    Then every operation excludes cutting moves inside its inflated keep-out region
    And the drilling operation skips blocked holes with a warning
    And every operation still cuts its remaining unblocked areas

  Scenario: Excluding the entire cutting area with a keep-out region fails toolpath generation with a clear error
    Given a 3D surfacing operation whose keep-out region covers the entire machining area
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an empty toolpath error

  Scenario: A rotary axial keep-out zone splits rotary passes across the obstruction with safe radial retracts
    Given a 4th-axis rotary setup with a rotary axial keep-out band across the center of the workpiece
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation for the setup
    Then rotary passes machine both sides of the axial keep-out band with safe radial retracts across the obstruction
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Indexed rotary fixture avoidance excludes clamps on the active machined face and ignores clamps rotated underneath the workpiece
    Given an indexed 3+1 rotary setup with a top-side workholding fixture and facing operations at opposite index angles with fixture avoidance enabled
    When I generate toolpaths for the setup
    Then the active-face indexed pass excludes the top-side fixture
    And the opposite-face indexed pass machines across the center unobstructed
