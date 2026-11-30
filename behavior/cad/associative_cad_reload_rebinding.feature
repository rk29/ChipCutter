@cad @associativity
Feature: Associative Feature Rebinding on CAD Reload
  As a CNC Machinist
  I want reloading a revised STEP model to rebind moved features automatically
  So that affected operations track the new feature position and prompt regeneration

  Scenario: Reloading a revised STEP model with a moved bore rebinds the hole operation and flags it for regeneration
    Given a project referencing an initial STEP model with a generated hole operation bound to a cylindrical bore
    When I reload a revised STEP model in which that bore is moved within rebinding range
    Then the hole operation automatically rebinds to the moved bore in the revised model
    And the hole operation is flagged as out of date and needing regeneration
