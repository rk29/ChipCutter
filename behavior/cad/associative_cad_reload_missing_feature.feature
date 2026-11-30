@cad @associativity
Feature: Associative CAD Reload Missing Feature Handling
  As a CNC Machinist
  I want reloading a revised STEP model where a bound bore was removed to flag the operation for re-selection
  So that I can re-pick the feature without losing my configured tool and machining parameters

  Scenario: Reloading a revised STEP model where a bound bore was removed flags the operation as needing re-selection while preserving its configured machining parameters
    Given a project referencing an initial STEP model with a generated hole operation bound to a cylindrical bore
    When I reload a revised STEP model in which that cylindrical bore has been removed
    Then the hole operation is flagged as needing re-selection
    And the hole operation preserves its configured tool, preset, and machining parameters
